//! Records the pictures a scan decodes, for a user to send us when the scan fails.

use std::{
    fmt::Write as _,
    fs::File,
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    sync::{
        mpsc::{self, Receiver, SyncSender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

use bwk_bbqr::Progress;
use bwk_qr::image::Image;
#[cfg(unix)]
use flate2::{write::GzEncoder, Compression};
#[cfg(unix)]
use tar::{Builder, Header};
#[cfg(windows)]
use zip::{write::FileOptions, ZipWriter};

use crate::VERSION;

/// A minute of scan: the first pictures are lost to aiming and focusing the camera.
pub const MAX_PICTURES: usize = 120;
const INTERVAL: Duration = Duration::from_millis(500);
/// The pictures waiting to be written. More are skipped, so a slow disk does not slow the
/// scan.
const QUEUED_PICTURES: usize = 4;
const REPORT: &str = "scan.txt";
#[cfg(unix)]
pub const PACKAGE_EXTENSION: &str = "tar.gz";
#[cfg(windows)]
pub const PACKAGE_EXTENSION: &str = "zip";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum RecordingState {
    #[default]
    Off,
    ChoosingFile,
    On,
    Saved(PathBuf),
    Failed(String),
}

/// The file the camera thread records to, none while recording is off.
#[derive(Debug, Clone, Default)]
pub struct RecordingFile(Arc<Mutex<Option<PathBuf>>>);

impl RecordingFile {
    fn set(&self, path: Option<PathBuf>) {
        *self.0.lock().expect("poisoned") = path;
    }

    pub fn get(&self) -> Option<PathBuf> {
        self.0.lock().expect("poisoned").clone()
    }
}

/// The recording of one scan. It holds pictures of the user's wallet, so it is off for each
/// new scan and never kept in the settings.
#[derive(Debug, Default)]
pub struct Recording {
    state: RecordingState,
    file: RecordingFile,
}

impl Recording {
    pub fn state(&self) -> &RecordingState {
        &self.state
    }

    pub fn file(&self) -> &RecordingFile {
        &self.file
    }

    pub fn is_requested(&self) -> bool {
        matches!(
            self.state,
            RecordingState::ChoosingFile | RecordingState::On
        )
    }

    pub fn choose_file(&mut self) {
        self.state = RecordingState::ChoosingFile;
    }

    /// Records to the file chosen, unless this scan did not ask for it: the scan may have
    /// changed while the file dialog was open.
    pub fn start(&mut self, path: Option<PathBuf>) {
        if self.state != RecordingState::ChoosingFile {
            return;
        }
        self.state = match path {
            Some(_) => RecordingState::On,
            None => RecordingState::Off,
        };
        self.file.set(path);
    }

    pub fn stop(&mut self) {
        self.state = RecordingState::Off;
        self.file.set(None);
    }

    pub fn ended(&mut self, saved: Result<PathBuf, String>) {
        // the user already asked for the next recording
        if self.state == RecordingState::ChoosingFile {
            return;
        }
        self.file.set(None);
        self.state = match saved {
            Ok(path) => RecordingState::Saved(path),
            Err(error) => RecordingState::Failed(error),
        };
    }
}

struct Picture {
    grey: Image,
    at: Duration,
    decoding: Duration,
    progress: Option<Progress>,
}

/// Writes the pictures on its own thread. Dropping it completes the file.
pub struct Recorder {
    pictures: SyncSender<Picture>,
    started: Instant,
    last: Option<Instant>,
}

impl Recorder {
    /// `on_end` is called once the file is complete or its writing failed.
    pub fn start(
        path: PathBuf,
        camera: String,
        on_end: impl FnOnce(Result<PathBuf, String>) + Send + 'static,
    ) -> io::Result<Self> {
        let (sender, receiver) = mpsc::sync_channel(QUEUED_PICTURES);
        thread::Builder::new()
            .name("liana-qr-recorder".to_owned())
            .spawn(move || {
                on_end(match write_package(&path, &camera, &receiver) {
                    Ok(count) => {
                        log::info!("saved {count} camera picture(s) to {}", path.display());
                        Ok(path)
                    }
                    Err(error) => {
                        log::error!("could not save the camera pictures: {error}");
                        Err(error.to_string())
                    }
                });
            })?;
        Ok(Self {
            pictures: sender,
            started: Instant::now(),
            last: None,
        })
    }

    pub fn record(&mut self, grey: &Image, decoding: Duration, progress: Option<Progress>) {
        if self.last.is_some_and(|last| last.elapsed() < INTERVAL) {
            return;
        }
        self.last = Some(Instant::now());
        let _ = self.pictures.try_send(Picture {
            grey: grey.clone(),
            at: self.started.elapsed(),
            decoding,
            progress,
        });
    }
}

#[cfg(unix)]
struct Package(Builder<GzEncoder<BufWriter<File>>>);

#[cfg(unix)]
impl Package {
    fn create(path: &Path) -> io::Result<Self> {
        let file = BufWriter::new(File::create(path)?);
        Ok(Self(Builder::new(GzEncoder::new(
            file,
            Compression::fast(),
        ))))
    }

    fn add(&mut self, name: &str, data: &[u8]) -> io::Result<()> {
        let mut header = Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o600);
        self.0.append_data(&mut header, name, data)
    }

    fn finish(self) -> io::Result<()> {
        self.0.into_inner()?.finish()?.flush()
    }
}

#[cfg(windows)]
struct Package(ZipWriter<BufWriter<File>>);

#[cfg(windows)]
impl Package {
    fn create(path: &Path) -> io::Result<Self> {
        Ok(Self(ZipWriter::new(BufWriter::new(File::create(path)?))))
    }

    fn add(&mut self, name: &str, data: &[u8]) -> io::Result<()> {
        self.0.start_file(name, FileOptions::default())?;
        self.0.write_all(data)
    }

    fn finish(mut self) -> io::Result<()> {
        self.0.finish()?.flush()
    }
}

/// Writes up to [`MAX_PICTURES`] pictures and the report, returns how many pictures.
fn write_package(path: &Path, camera: &str, pictures: &Receiver<Picture>) -> io::Result<usize> {
    let mut package = Package::create(path)?;
    let mut report = format!(
        "Liana {VERSION} on {} {}\ncamera {camera}\n",
        std::env::consts::OS,
        std::env::consts::ARCH,
    );
    let mut count = 0;
    for picture in pictures.iter().take(MAX_PICTURES) {
        let name = format!("{count:03}.bmp");
        package.add(&name, &encode_bmp(&picture.grey))?;
        let read = picture
            .progress
            .map(|progress| format!("{} of {}", progress.seen(), progress.total()))
            .unwrap_or_else(|| "none".to_owned());
        let _ = writeln!(
            report,
            "{name} at {} ms, decoded in {} ms, QR frames read so far: {read}",
            picture.at.as_millis(),
            picture.decoding.as_millis(),
        );
        count += 1;
    }
    package.add(REPORT, report.as_bytes())?;
    package.finish()?;
    Ok(count)
}

/// An uncompressed BMP of 8 bits per pixel, a format simple enough to need no crate.
fn encode_bmp(grey: &Image) -> Vec<u8> {
    const FILE_HEADER: u32 = 14;
    const INFO_HEADER: u32 = 40;
    const GREYS: u32 = 256;
    const PIXELS_AT: u32 = FILE_HEADER + INFO_HEADER + GREYS * 4;

    let side = grey.side();
    // each row is padded to 4 bytes
    let row = side.next_multiple_of(4);
    let pixels = row * side;
    let mut data = Vec::with_capacity((PIXELS_AT + pixels) as usize);
    data.extend(b"BM");
    for field in [PIXELS_AT + pixels, 0, PIXELS_AT, INFO_HEADER, side, side] {
        data.extend(field.to_le_bytes());
    }
    // one plane, 8 bits per pixel
    for field in [1u16, 8] {
        data.extend(field.to_le_bytes());
    }
    // no compression, no print resolution
    for field in [0, pixels, 0, 0, GREYS, 0] {
        data.extend(field.to_le_bytes());
    }
    for grey in 0..=u8::MAX {
        data.extend([grey, grey, grey, 0]);
    }
    // the rows go from the bottom to the top
    for line in grey.data().chunks_exact(side as usize).rev() {
        data.extend(line);
        data.resize(data.len() + (row - side) as usize, 0);
    }
    data
}

#[cfg(test)]
mod tests {
    use std::{
        fs::File,
        io::Read,
        path::{Path, PathBuf},
        sync::mpsc,
        time::Duration,
    };

    use bwk_bbqr::Progress;
    use bwk_qr::image::Image;
    #[cfg(unix)]
    use flate2::read::GzDecoder;
    #[cfg(unix)]
    use tar::Archive;
    #[cfg(windows)]
    use zip::ZipArchive;

    use crate::airgap::recorder::{
        write_package, Picture, Recorder, Recording, RecordingState, MAX_PICTURES,
        PACKAGE_EXTENSION, REPORT,
    };

    fn package_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "liana-{name}-{}.{PACKAGE_EXTENSION}",
            std::process::id()
        ))
    }

    fn picture(progress: Option<Progress>) -> Picture {
        Picture {
            grey: Image::from_fn(3, |x, y| (y * 3 + x) as u8),
            at: Duration::from_millis(400),
            decoding: Duration::from_millis(15),
            progress,
        }
    }

    #[cfg(unix)]
    fn entries(path: &Path) -> Vec<(String, Vec<u8>)> {
        Archive::new(GzDecoder::new(File::open(path).unwrap()))
            .entries()
            .unwrap()
            .map(|entry| {
                let mut entry = entry.unwrap();
                let name = entry.path().unwrap().display().to_string();
                let mut data = Vec::new();
                entry.read_to_end(&mut data).unwrap();
                (name, data)
            })
            .collect()
    }

    #[cfg(windows)]
    fn entries(path: &Path) -> Vec<(String, Vec<u8>)> {
        let mut package = ZipArchive::new(File::open(path).unwrap()).unwrap();
        (0..package.len())
            .map(|index| {
                let mut entry = package.by_index(index).unwrap();
                let mut data = Vec::new();
                entry.read_to_end(&mut data).unwrap();
                (entry.name().to_owned(), data)
            })
            .collect()
    }

    #[test]
    fn a_package_holds_the_exact_pictures_and_their_report() {
        let path = package_path("pictures");
        let (sender, receiver) = mpsc::channel();
        sender.send(picture(None)).unwrap();
        sender
            .send(picture(Some(Progress {
                received: vec![true, false, true],
                last: 2,
            })))
            .unwrap();
        drop(sender);
        assert_eq!(write_package(&path, "webcam", &receiver).unwrap(), 2);

        let entries = entries(&path);
        let names: Vec<&str> = entries.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["000.bmp", "001.bmp", REPORT]);
        let bmp = &entries[1].1;
        assert_eq!(bmp[..2], *b"BM");
        assert_eq!(bmp.len(), 14 + 40 + 256 * 4 + 3 * 4);
        assert_eq!(bmp[bmp.len() - 12..], [6, 7, 8, 0, 3, 4, 5, 0, 0, 1, 2, 0]);
        let report = String::from_utf8(entries[2].1.clone()).unwrap();
        let lines: Vec<&str> = report.lines().skip(1).collect();
        assert_eq!(
            lines,
            [
                "camera webcam",
                "000.bmp at 400 ms, decoded in 15 ms, QR frames read so far: none",
                "001.bmp at 400 ms, decoded in 15 ms, QR frames read so far: 2 of 3",
            ]
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_package_is_complete_once_it_holds_the_most_pictures() {
        let path = package_path("limit");
        let (sender, receiver) = mpsc::channel();
        for _ in 0..=MAX_PICTURES {
            sender.send(picture(None)).unwrap();
        }
        // the sender is still there: only the limit ends it
        assert_eq!(
            write_package(&path, "webcam", &receiver).unwrap(),
            MAX_PICTURES
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn dropping_the_recorder_completes_the_file() {
        let path = package_path("drop");
        let (sender, receiver) = mpsc::channel();
        let mut recorder = Recorder::start(path.clone(), "webcam".to_owned(), move |saved| {
            sender.send(saved).unwrap()
        })
        .unwrap();
        // the second one comes before the interval
        for _ in 0..2 {
            recorder.record(&picture(None).grey, Duration::ZERO, None);
        }
        drop(recorder);
        assert_eq!(receiver.recv().unwrap(), Ok(path.clone()));
        assert_eq!(entries(&path).len(), 2);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_created_is_reported() {
        let (sender, receiver) = mpsc::channel();
        let _recorder = Recorder::start(
            package_path("missing").join("scan.zip"),
            "webcam".to_owned(),
            move |saved| sender.send(saved).unwrap(),
        )
        .unwrap();
        assert!(receiver.recv().unwrap().is_err());
    }

    #[test]
    fn a_recording_is_off_until_its_own_file_is_chosen() {
        let path = PathBuf::from("scan.zip");
        let mut recording = Recording::default();
        assert_eq!(recording.state(), &RecordingState::Off);
        // a file chosen for an earlier scan
        recording.start(Some(path.clone()));
        assert_eq!(recording.state(), &RecordingState::Off);
        assert_eq!(recording.file().get(), None);

        recording.choose_file();
        assert_eq!(recording.file().get(), None);
        recording.start(None);
        assert_eq!(recording.state(), &RecordingState::Off);

        recording.choose_file();
        recording.start(Some(path.clone()));
        assert_eq!(recording.state(), &RecordingState::On);
        assert_eq!(recording.file().get(), Some(path));
        recording.stop();
        assert_eq!(recording.state(), &RecordingState::Off);
        assert_eq!(recording.file().get(), None);
    }

    #[test]
    fn a_recording_that_ends_on_its_own_turns_off() {
        let path = PathBuf::from("scan.zip");
        for (saved, state) in [
            (Ok(path.clone()), RecordingState::Saved(path.clone())),
            (
                Err("disk full".to_owned()),
                RecordingState::Failed("disk full".to_owned()),
            ),
        ] {
            let mut recording = Recording::default();
            recording.choose_file();
            recording.start(Some(path.clone()));
            recording.ended(saved);
            assert_eq!(recording.state(), &state);
            assert!(!recording.is_requested());
            assert_eq!(recording.file().get(), None);
        }
    }
}
