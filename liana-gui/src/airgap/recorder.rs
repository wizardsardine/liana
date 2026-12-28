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
use zip::{result::ZipError, write::FileOptions, CompressionMethod, ZipWriter};

use crate::VERSION;

/// A minute of scan: the first pictures are lost to aiming and focusing the camera.
pub const MAX_PICTURES: usize = 120;
const INTERVAL: Duration = Duration::from_millis(500);
/// The pictures waiting to be written. More are skipped, so a slow disk does not slow the
/// scan.
const QUEUED_PICTURES: usize = 4;
const REPORT: &str = "scan.txt";

#[derive(Debug, thiserror::Error)]
pub enum RecordError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Zip(#[from] ZipError),
    #[error(transparent)]
    Png(#[from] png::EncodingError),
}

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

/// Writes up to [`MAX_PICTURES`] pictures and the report, returns how many pictures.
fn write_package(
    path: &Path,
    camera: &str,
    pictures: &Receiver<Picture>,
) -> Result<usize, RecordError> {
    // the pictures are already compressed
    let options = FileOptions::default().compression_method(CompressionMethod::Stored);
    let mut package = ZipWriter::new(BufWriter::new(File::create(path)?));
    let mut report = format!(
        "Liana {VERSION} on {} {}\ncamera {camera}\n",
        std::env::consts::OS,
        std::env::consts::ARCH,
    );
    let mut count = 0;
    for picture in pictures.iter().take(MAX_PICTURES) {
        let name = format!("{count:03}.png");
        package.start_file(name.as_str(), options)?;
        package.write_all(&encode_png(&picture.grey)?)?;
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
    package.start_file(REPORT, options)?;
    package.write_all(report.as_bytes())?;
    package.finish()?.flush()?;
    Ok(count)
}

fn encode_png(grey: &Image) -> Result<Vec<u8>, png::EncodingError> {
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, grey.side(), grey.side());
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(grey.data())?;
    writer.finish()?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use std::{
        fs::File,
        io::{Cursor, Read},
        path::PathBuf,
        sync::mpsc,
        time::Duration,
    };

    use bwk_bbqr::Progress;
    use bwk_qr::image::Image;
    use zip::ZipArchive;

    use crate::airgap::recorder::{
        write_package, Picture, Recorder, Recording, RecordingState, MAX_PICTURES, REPORT,
    };

    fn package_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("liana-{name}-{}.zip", std::process::id()))
    }

    fn picture(progress: Option<Progress>) -> Picture {
        Picture {
            grey: Image::from_fn(3, |x, y| (y * 3 + x) as u8),
            at: Duration::from_millis(400),
            decoding: Duration::from_millis(15),
            progress,
        }
    }

    fn entry(package: &mut ZipArchive<File>, name: &str) -> Vec<u8> {
        let mut data = Vec::new();
        package
            .by_name(name)
            .unwrap()
            .read_to_end(&mut data)
            .unwrap();
        data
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

        let mut package = ZipArchive::new(File::open(&path).unwrap()).unwrap();
        assert_eq!(package.len(), 3);
        let png = entry(&mut package, "001.png");
        let mut reader = png::Decoder::new(Cursor::new(png)).read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size()];
        reader.next_frame(&mut pixels).unwrap();
        assert_eq!(pixels, [0, 1, 2, 3, 4, 5, 6, 7, 8]);
        let report = String::from_utf8(entry(&mut package, REPORT)).unwrap();
        let lines: Vec<&str> = report.lines().skip(1).collect();
        assert_eq!(
            lines,
            [
                "camera webcam",
                "000.png at 400 ms, decoded in 15 ms, QR frames read so far: none",
                "001.png at 400 ms, decoded in 15 ms, QR frames read so far: 2 of 3",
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
        let package = ZipArchive::new(File::open(&path).unwrap()).unwrap();
        assert_eq!(package.len(), 2);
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
