use std::{
    collections::VecDeque,
    hash::{Hash, Hasher},
    path::PathBuf,
    pin::Pin,
    sync::{
        atomic::{AtomicBool, AtomicU8, Ordering},
        Arc, Mutex,
    },
    task::{Context, Poll},
    thread,
    time::{Duration, Instant},
};

use bwk_bbqr::Progress;
use bwk_camera::{
    capture::{Camera, CameraId, CameraInfo},
    error::Error as CaptureError,
    Config,
};
use bwk_qr::{
    decoder::{Decoded, Decoder},
    image::Image,
};
use iced::{futures::Stream, widget::image, Subscription};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::airgap::recorder::{Recorder, Recording, RecordingFile};

const CAPTURE: Config = Config {
    min_fps: 24,
    fallback_fps: Some(10),
    fine_scan: false,
};
const PREVIEW_MAX_SIDE: u32 = 480;
const SCAN_GUIDE_RGBA: [u8; 4] = [0, 255, 102, 255];
const SCAN_TIMEOUT: Duration = Duration::from_secs(300);
const FRAME_WAIT: Duration = Duration::from_millis(100);
const NO_PICTURE_LIMIT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CameraFailure {
    #[error("Camera permission denied")]
    PermissionDenied,
    #[error("No camera is available")]
    Unavailable,
    #[error("The camera is already in use")]
    Busy,
    #[error("Camera capture failed: {0}")]
    Capture(String),
    #[error("Nothing was scanned in time")]
    TimedOut,
    #[error("The camera sends no picture")]
    NoPicture,
}

impl From<CaptureError> for CameraFailure {
    fn from(error: CaptureError) -> Self {
        match error {
            CaptureError::NoCamera => Self::Unavailable,
            CaptureError::Busy => Self::Busy,
            CaptureError::PermissionDenied => Self::PermissionDenied,
            CaptureError::Capture(error) => Self::Capture(error),
            CaptureError::NoPicture { .. } => Self::NoPicture,
            error @ (CaptureError::NoSuitableMode { .. }
            | CaptureError::StreamEnded
            | CaptureError::EmptyFrameSize { .. }) => Self::Capture(error.to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CameraEvent {
    Frame {
        side: u32,
        rgba: Vec<u8>,
    },
    Progress(Progress),
    Payload(Vec<u8>),
    Failure(CameraFailure),
    /// The file of the pictures recorded, or why it could not be written.
    Recorded(Result<PathBuf, String>),
}

pub async fn request_camera_access() -> Result<Vec<CameraInfo>, CameraFailure> {
    let cameras = tokio::task::spawn_blocking(|| bwk_camera::capture::list().recv())
        .await
        .map_err(|_| CameraFailure::Unavailable)
        .and_then(|listed| listed.map_err(|_| CameraFailure::Unavailable))
        .and_then(|cameras| cameras.map_err(CameraFailure::from))
        .inspect_err(|failure| log::error!("could not list the cameras: {failure}"))?;
    log::debug!("{} camera(s) available", cameras.len());
    Ok(cameras)
}

/// Flips the camera picture, for a camera that delivers it mirrored or upside down.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Flip {
    pub horizontal: bool,
    pub vertical: bool,
}

impl Flip {
    pub fn apply(self, grey: Image) -> Image {
        if !self.horizontal && !self.vertical {
            return grey;
        }
        let last = grey.side().saturating_sub(1);
        Image::from_fn(grey.side(), |x, y| {
            let x = if self.horizontal { last - x } else { x };
            let y = if self.vertical { last - y } else { y };
            grey.pixel(x, y)
        })
    }
}

/// The flip the camera thread reads for each frame, so a change applies to the next one.
#[derive(Debug, Clone, Default)]
pub struct SharedFlip(Arc<AtomicU8>);

impl SharedFlip {
    const HORIZONTAL: u8 = 1;
    const VERTICAL: u8 = 2;

    pub fn new(flip: Flip) -> Self {
        let shared = Self::default();
        shared.set(flip);
        shared
    }

    pub fn set(&self, flip: Flip) {
        let mut bits = 0;
        if flip.horizontal {
            bits |= Self::HORIZONTAL;
        }
        if flip.vertical {
            bits |= Self::VERTICAL;
        }
        self.0.store(bits, Ordering::Relaxed);
    }

    pub fn get(&self) -> Flip {
        let bits = self.0.load(Ordering::Relaxed);
        Flip {
            horizontal: bits & Self::HORIZONTAL != 0,
            vertical: bits & Self::VERTICAL != 0,
        }
    }
}

/// A scan of `camera`. Only the camera identifies it, so a flip or recording change keeps
/// the scan running.
struct ScanTarget {
    camera: CameraId,
    flip: SharedFlip,
    recording: RecordingFile,
}

impl Hash for ScanTarget {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.camera.hash(state);
    }
}

pub struct CameraScanner {
    camera: CameraId,
    flip: SharedFlip,
    pub recording: Recording,
    pub frame: Option<image::Handle>,
    pub progress: Option<Progress>,
}

impl CameraScanner {
    pub fn new(camera: &CameraInfo, flip: Flip) -> Self {
        Self {
            camera: camera.id.clone(),
            flip: SharedFlip::new(flip),
            recording: Recording::default(),
            frame: None,
            progress: None,
        }
    }

    pub fn subscription(&self) -> Subscription<CameraEvent> {
        Subscription::run_with(
            ScanTarget {
                camera: self.camera.clone(),
                flip: self.flip.clone(),
                recording: self.recording.file().clone(),
            },
            scan,
        )
    }

    pub fn set_flip(&self, flip: Flip) {
        self.flip.set(flip);
    }

    pub fn update(&mut self, event: CameraEvent) -> Option<Result<Vec<u8>, CameraFailure>> {
        match event {
            CameraEvent::Frame { side, rgba } => {
                self.frame = Some(image::Handle::from_rgba(side, side, rgba))
            }
            CameraEvent::Progress(progress) => self.progress = Some(progress),
            CameraEvent::Payload(bytes) => return Some(Ok(bytes)),
            CameraEvent::Failure(failure) => return Some(Err(failure)),
            CameraEvent::Recorded(saved) => self.recording.ended(saved),
        }
        None
    }
}

#[derive(Default)]
struct PendingEvents {
    important: VecDeque<CameraEvent>,
    progress: Option<Progress>,
    frame: Option<(u32, Vec<u8>)>,
}

impl PendingEvents {
    fn push(&mut self, event: CameraEvent) {
        match event {
            CameraEvent::Frame { side, rgba } => self.frame = Some((side, rgba)),
            CameraEvent::Progress(progress) => self.progress = Some(progress),
            CameraEvent::Payload(_) | CameraEvent::Failure(_) | CameraEvent::Recorded(_) => {
                self.important.push_back(event)
            }
        }
    }

    fn pop(&mut self) -> Option<CameraEvent> {
        if let Some(event) = self.important.pop_front() {
            return Some(event);
        }
        if let Some(progress) = self.progress.take() {
            return Some(CameraEvent::Progress(progress));
        }
        self.frame
            .take()
            .map(|(side, rgba)| CameraEvent::Frame { side, rgba })
    }
}

fn camera_channel(stop: Arc<AtomicBool>) -> (CameraSender, CameraListener) {
    let pending = Arc::new(Mutex::new(PendingEvents::default()));
    let (notify_tx, notify_rx) = mpsc::channel(1);
    (
        CameraSender {
            pending: pending.clone(),
            notify: notify_tx,
        },
        CameraListener {
            pending,
            notify: notify_rx,
            stop,
        },
    )
}

fn scan(target: &ScanTarget) -> CameraListener {
    let stop = Arc::new(AtomicBool::new(false));
    let (sender, listener) = camera_channel(stop.clone());
    let failure = sender.clone();
    let (camera, flip) = (target.camera.clone(), target.flip.clone());
    let recording = target.recording.clone();
    if let Err(error) = thread::Builder::new()
        .name("liana-qr-camera".to_owned())
        .spawn(move || run_camera(&camera, &flip, &recording, &stop, &sender))
    {
        failure.send(CameraEvent::Failure(CameraFailure::Capture(
            error.to_string(),
        )));
    }
    listener
}

#[derive(Clone)]
struct CameraSender {
    pending: Arc<Mutex<PendingEvents>>,
    notify: mpsc::Sender<()>,
}

impl CameraSender {
    fn send(&self, event: CameraEvent) {
        match &event {
            CameraEvent::Payload(payload) => {
                log::debug!("scanned a complete {} byte message", payload.len());
            }
            CameraEvent::Failure(failure) => log::error!("camera stopped: {failure}"),
            _ => {}
        }
        self.pending.lock().expect("poisoned").push(event);
        let _ = self.notify.try_send(());
    }
}

struct CameraListener {
    pending: Arc<Mutex<PendingEvents>>,
    notify: mpsc::Receiver<()>,
    stop: Arc<AtomicBool>,
}

impl Stream for CameraListener {
    type Item = CameraEvent;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        loop {
            if let Some(event) = this.pending.lock().expect("poisoned").pop() {
                return Poll::Ready(Some(event));
            }
            match this.notify.poll_recv(cx) {
                Poll::Ready(Some(())) => continue,
                Poll::Ready(None) => {
                    return Poll::Ready(this.pending.lock().expect("poisoned").pop());
                }
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

impl Drop for CameraListener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

/// The recorder of the file set, the one running or a new one, none when no file is set.
fn follow_recording(
    recorder: Option<Recorder>,
    recording: &RecordingFile,
    camera: &CameraId,
    sender: &CameraSender,
) -> Option<Recorder> {
    let path = recording.get()?;
    if recorder.is_some() {
        return recorder;
    }
    let on_end = {
        let sender = sender.clone();
        move |saved| sender.send(CameraEvent::Recorded(saved))
    };
    Recorder::start(path, camera.to_string(), on_end)
        .map_err(|error| sender.send(CameraEvent::Recorded(Err(error.to_string()))))
        .ok()
}

fn run_camera(
    id: &CameraId,
    flip: &SharedFlip,
    recording: &RecordingFile,
    stop: &AtomicBool,
    sender: &CameraSender,
) {
    let camera = match Camera::start(id, CAPTURE) {
        Ok(camera) => camera,
        Err(error) => return sender.send(CameraEvent::Failure(error.into())),
    };
    let mut decoder = Decoder::new();
    let started = Instant::now();
    let mut last_progress: Option<Progress> = None;
    let mut last_payload: Option<Vec<u8>> = None;
    let mut recorder: Option<Recorder> = None;
    while !stop.load(Ordering::Acquire) {
        recorder = follow_recording(recorder, recording, id, sender);
        if started.elapsed() > SCAN_TIMEOUT {
            sender.send(CameraEvent::Failure(CameraFailure::TimedOut));
            break;
        }
        if let Some(error) = camera.failure() {
            sender.send(CameraEvent::Failure(error.into()));
            break;
        }
        if let Err(error) = camera.check_picture(NO_PICTURE_LIMIT) {
            sender.send(CameraEvent::Failure(error.into()));
            break;
        }
        let Some(frame) = camera.wait_frame(FRAME_WAIT) else {
            continue;
        };
        let grey = flip.get().apply(frame.grey());
        let decoding = Instant::now();
        let decoded = decoder.process(&grey);
        if let Some(recorder) = &mut recorder {
            recorder.record(&grey, decoding.elapsed(), decoder.progress());
        }
        match decoded {
            Ok(decoded) => {
                if let Some(payload) = decoded.and_then(bytes) {
                    if last_payload.as_ref() != Some(&payload) {
                        last_payload = Some(payload.clone());
                        sender.send(CameraEvent::Payload(payload));
                    }
                }
                if let Some(progress) = decoder.progress() {
                    if last_progress.as_ref() != Some(&progress) {
                        log::debug!(
                            "read {} of {} QR frame(s)",
                            progress.seen(),
                            progress.total(),
                        );
                        last_progress = Some(progress.clone());
                        sender.send(CameraEvent::Progress(progress));
                    }
                }
            }
            Err(error) => {
                log::debug!("dropped a frame the scanner refused: {error}");
                decoder.reset();
            }
        }
        let (side, rgba) = preview(&grey);
        sender.send(CameraEvent::Frame { side, rgba });
    }
}

fn bytes(decoded: Decoded) -> Option<Vec<u8>> {
    match decoded {
        Decoded::Bytes(payload) => Some(payload),
        Decoded::Text(_) | Decoded::Binary(_) => None,
    }
}

fn preview(grey: &Image) -> (u32, Vec<u8>) {
    let factor = grey.side().div_ceil(PREVIEW_MAX_SIDE).max(1);
    let shrunk = grey.shrink(factor);
    let side = shrunk.side();
    let mut rgba = Vec::with_capacity((side as usize).pow(2) * 4);
    for y in 0..side {
        for x in (0..side).rev() {
            let value = shrunk.pixel(x, y);
            rgba.extend_from_slice(&[value, value, value, 255]);
        }
    }
    draw_scan_guide(side, &mut rgba);
    (side, rgba)
}

fn draw_scan_guide(side: u32, rgba: &mut [u8]) {
    let guide = side * 3 / 5;
    if guide < 4 {
        return;
    }
    let left = (side - guide) / 2;
    let top = left;
    let right = left + guide - 1;
    let bottom = right;
    let corner = (guide / 5).max(12).min(guide);
    let thickness = 3u32.min(guide);
    let mut paint = |x: u32, y: u32| {
        let offset = ((y as usize * side as usize) + x as usize) * 4;
        rgba[offset..offset + 4].copy_from_slice(&SCAN_GUIDE_RGBA);
    };
    for line in 0..thickness {
        for distance in 0..corner {
            paint(left + distance, top + line);
            paint(left + line, top + distance);
            paint(right - distance, top + line);
            paint(right - line, top + distance);
            paint(left + distance, bottom - line);
            paint(left + line, bottom - distance);
            paint(right - distance, bottom - line);
            paint(right - line, bottom - distance);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{atomic::AtomicBool, Arc};

    use bwk_bbqr::Progress;
    use bwk_camera::{capture::Stage, error::Error as CaptureError};
    use bwk_qr::image::Image;
    use iced::futures::StreamExt;

    use crate::airgap::camera::{
        camera_channel, draw_scan_guide, preview, CameraEvent, CameraFailure, Flip, SharedFlip,
        PREVIEW_MAX_SIDE,
    };

    fn frame(side: u32) -> CameraEvent {
        CameraEvent::Frame {
            side,
            rgba: Vec::new(),
        }
    }

    fn progress(last: usize) -> CameraEvent {
        CameraEvent::Progress(Progress {
            received: vec![true; 3],
            last,
        })
    }

    #[tokio::test]
    async fn pending_events_keep_every_message_and_only_the_latest_frame() {
        let (sender, mut listener) = camera_channel(Arc::new(AtomicBool::new(false)));
        for event in [
            frame(1),
            progress(0),
            CameraEvent::Payload(vec![1]),
            frame(2),
            progress(1),
            CameraEvent::Payload(vec![2]),
            frame(3),
        ] {
            sender.send(event);
        }
        drop(sender);

        let mut received = Vec::new();
        while let Some(event) = listener.next().await {
            received.push(event);
        }
        assert_eq!(
            received,
            vec![
                CameraEvent::Payload(vec![1]),
                CameraEvent::Payload(vec![2]),
                progress(1),
                frame(3),
            ]
        );
    }

    #[tokio::test]
    async fn dropping_the_sender_wakes_and_ends_the_listener() {
        let (sender, mut listener) = camera_channel(Arc::new(AtomicBool::new(false)));
        let task = tokio::spawn(async move { listener.next().await });
        tokio::task::yield_now().await;
        drop(sender);
        assert_eq!(task.await.unwrap(), None);
    }

    #[test]
    fn a_camera_with_no_picture_fails_on_its_own() {
        for stage in [Stage::Opening, Stage::Streaming] {
            assert_eq!(
                CameraFailure::from(CaptureError::NoPicture { stage }),
                CameraFailure::NoPicture
            );
        }
    }

    #[test]
    fn the_preview_is_mirrored_averaged_and_bounded() {
        let grey = Image::from_fn(4, |x, y| (y * 4 + x) as u8);
        let (side, rgba) = preview(&grey);
        assert_eq!(side, 4);
        assert_eq!(rgba.len(), 4 * 4 * 4);
        assert_eq!(&rgba[..4], &[3, 3, 3, 255]);

        // one white column in three: every preview pixel is the mean of its block
        let (side, rgba) = preview(&Image::from_fn(
            1080,
            |x, _| if x % 3 == 0 { 255 } else { 0 },
        ));
        assert!(side <= PREVIEW_MAX_SIDE);
        assert_eq!(&rgba[..4], &[85, 85, 85, 255]);
    }

    #[test]
    fn each_flip_turns_the_picture_on_its_axis() {
        let grey = || Image::from_fn(2, |x, y| (y * 2 + x) as u8);
        let pixels = |flip: Flip| flip.apply(grey()).data().to_vec();
        assert_eq!(pixels(Flip::default()), [0, 1, 2, 3]);
        let horizontal = Flip {
            horizontal: true,
            vertical: false,
        };
        assert_eq!(pixels(horizontal), [1, 0, 3, 2]);
        let vertical = Flip {
            horizontal: false,
            vertical: true,
        };
        assert_eq!(pixels(vertical), [2, 3, 0, 1]);
        let both = Flip {
            horizontal: true,
            vertical: true,
        };
        assert_eq!(pixels(both), [3, 2, 1, 0]);
    }

    #[test]
    fn a_flip_set_during_a_scan_reaches_the_camera_thread() {
        let scanner = SharedFlip::new(Flip::default());
        let thread = scanner.clone();
        for horizontal in [false, true] {
            for vertical in [false, true] {
                let flip = Flip {
                    horizontal,
                    vertical,
                };
                scanner.set(flip);
                assert_eq!(thread.get(), flip);
            }
        }
    }

    #[test]
    fn a_tiny_preview_gets_its_guide_without_panicking() {
        for side in [7, 8, 12, 19] {
            let mut rgba = vec![0; side * side * 4];
            draw_scan_guide(side as u32, &mut rgba);
        }
    }
}
