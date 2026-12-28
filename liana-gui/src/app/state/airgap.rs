use std::path::PathBuf;

use bip377::{
    backend::rust_bitcoin::RustBitcoin,
    ll::{RequestId, REQUEST_ID_LEN},
    request,
};
use bwk_camera::capture::CameraInfo;
use bwk_qr::config::QrDensity;
use iced::{Subscription, Task};
use liana::miniscript::bitcoin::bip32::Fingerprint;
use liana_ui::{component::qr, Variant};

use crate::{
    airgap::{
        animation::AnimatedQr,
        camera::{request_camera_access, CameraEvent, CameraFailure, CameraScanner, Flip},
        device::{Answer, Exchange},
        error::Error,
        recorder::PACKAGE_EXTENSION,
    },
    app::settings::global::GlobalSettings,
    dir::LianaDirectory,
    export::get_path,
};

#[derive(Debug, Clone)]
pub enum Message {
    ToggleEnlarged,
    ToggleSettings,
    Density(QrDensity),
    FrameRate(f32), // Frames per second.
    Brightness(qr::Brightness),
    Flip(Flip),
    Record(bool),
    RecordTo(Option<PathBuf>),
    SaveSettings,
    Next,
    Scan,
    Cameras(Result<Vec<CameraInfo>, CameraFailure>),
    RetryCamera,
    RetriedCameras(Result<Vec<CameraInfo>, CameraFailure>),
    SelectCamera(String),
    Camera(CameraEvent),
    Back,
    Cancel,
}

#[derive(Debug, Clone)]
pub enum AirgapOutcome {
    Answer(Box<Answer>),
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    ShowRequest,
    Scanning,
    CameraRefused,
    Done,
}

pub struct AirgapModal {
    pub fingerprint: Option<Fingerprint>,
    pub title: String,
    /// The app showing the modal, named in the camera permission text.
    pub variant: Variant,
    pub exchange: Exchange,
    pub animation: AnimatedQr,
    pub phase: Phase,
    pub scanner: Option<CameraScanner>,
    /// `None` until the camera list arrives.
    pub cameras: Option<Result<Vec<CameraInfo>, CameraFailure>>,
    camera: Option<String>,
    settings_path: PathBuf,
    pub settings_expanded: bool,
    pub enlarged: bool,
    pub error: Option<Error>,
    pub outcome: Option<AirgapOutcome>,
}

impl AirgapModal {
    pub fn new(
        fingerprint: Option<Fingerprint>,
        title: String,
        request: request::Body<RustBitcoin>,
        datadir: &LianaDirectory,
        variant: Variant,
    ) -> Result<(Self, Task<Message>), Error> {
        let settings_path = GlobalSettings::path(datadir);
        let (display, camera) = GlobalSettings::load_airgap(&settings_path);
        let exchange = Exchange::new(request, request_id());
        let modal = Self {
            fingerprint,
            title,
            variant,
            animation: AnimatedQr::new(exchange.payload()?, display)?,
            camera,
            exchange,
            phase: Phase::ShowRequest,
            scanner: None,
            cameras: None,
            settings_path,
            settings_expanded: false,
            enlarged: false,
            error: None,
            outcome: None,
        };
        Ok((
            modal,
            Task::perform(request_camera_access(), Message::Cameras),
        ))
    }

    pub fn subscription(&self) -> Subscription<Message> {
        match (&self.phase, &self.scanner) {
            (Phase::ShowRequest, _) => self.animation.subscription().map(|_| Message::Next),
            (Phase::Scanning, Some(scanner)) => scanner.subscription().map(Message::Camera),
            _ => Subscription::none(),
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Next => self.animation.next(),
            Message::ToggleEnlarged => self.enlarged = !self.enlarged,
            Message::ToggleSettings => self.settings_expanded = !self.settings_expanded,
            Message::Density(density) => self.animation.set_density(density),
            Message::FrameRate(frame_rate) => self.animation.set_frame_rate(frame_rate),
            Message::Brightness(brightness) => self.animation.set_brightness(brightness),
            Message::Flip(flip) => {
                self.animation.set_flip(flip);
                if let Some(scanner) = &self.scanner {
                    scanner.set_flip(flip);
                }
                return self.save_settings();
            }
            Message::Record(record) => return self.record(record),
            Message::RecordTo(path) => {
                if let Some(scanner) = &mut self.scanner {
                    scanner.recording.start(path);
                }
            }
            Message::SaveSettings => return self.save_settings(),
            Message::Scan => self.start_scan(),
            Message::Cameras(cameras) => self.cameras = Some(cameras),
            Message::RetryCamera => {
                return Task::perform(request_camera_access(), Message::RetriedCameras)
            }
            Message::RetriedCameras(cameras) => {
                self.cameras = Some(cameras);
                if self.phase == Phase::CameraRefused {
                    self.start_scan();
                }
            }
            Message::SelectCamera(name) => return self.select_camera(name),
            Message::Camera(event) => self.on_camera_event(event),
            Message::Back => self.back_to_request(),
            Message::Cancel => self.finish(AirgapOutcome::Cancelled),
        }
        Task::none()
    }

    fn on_camera_event(&mut self, event: CameraEvent) {
        let payload = match self
            .scanner
            .as_mut()
            .and_then(|scanner| scanner.update(event))
        {
            Some(Ok(payload)) => payload,
            Some(Err(failure)) => return self.give_up_on_camera_event(failure),
            None => return,
        };
        match self.exchange.read(&payload) {
            Ok(answer) => {
                self.stop_camera();
                self.finish(AirgapOutcome::Answer(Box::new(answer)));
            }
            Err(error) => {
                self.stop_camera();
                self.error = Some(error);
                self.phase = Phase::ShowRequest;
            }
        }
    }

    fn start_scan(&mut self) {
        self.error = None;
        let flip = self.animation.settings().flip;
        match self.camera().map(|camera| CameraScanner::new(camera, flip)) {
            Ok(scanner) => {
                self.scanner = Some(scanner);
                self.phase = Phase::Scanning;
            }
            Err(failure) => self.give_up_on_camera_event(failure),
        }
    }

    fn record(&mut self, record: bool) -> Task<Message> {
        let Some(scanner) = &mut self.scanner else {
            return Task::none();
        };
        if !record {
            scanner.recording.stop();
            return Task::none();
        }
        scanner.recording.choose_file();
        let date = chrono::Local::now().format("%Y-%m-%d-%H-%M-%S");
        Task::perform(
            get_path(format!("liana-qr-scan-{date}.{PACKAGE_EXTENSION}"), true),
            Message::RecordTo,
        )
    }

    fn select_camera(&mut self, name: String) -> Task<Message> {
        let path = self.settings_path.clone();
        let camera_name = name.clone();
        let save = Task::future(async move {
            match tokio::task::spawn_blocking(move || {
                GlobalSettings::update_airgap_camera(&path, &camera_name)
            })
            .await
            {
                Ok(Ok(())) => {}
                Ok(Err(e)) => log::warn!("could not save the camera: {e}"),
                Err(e) => log::warn!("could not save the camera: {e}"),
            }
        })
        .discard();
        let scanned = self.camera().ok().map(|camera| camera.id.clone());
        self.camera = Some(name);
        let picked = self.camera().ok().map(|camera| &camera.id);
        if self.phase == Phase::Scanning && picked != scanned.as_ref() {
            self.start_scan();
        }
        save
    }

    fn back_to_request(&mut self) {
        self.stop_camera();
        self.error = None;
        self.phase = Phase::ShowRequest;
    }

    fn give_up_on_camera_event(&mut self, failure: CameraFailure) {
        self.stop_camera();
        if failure == CameraFailure::PermissionDenied {
            self.phase = Phase::CameraRefused;
        } else {
            self.error = Some(Error::Camera(failure));
            self.phase = Phase::ShowRequest;
        }
    }

    pub fn camera(&self) -> Result<&CameraInfo, CameraFailure> {
        let cameras = self
            .cameras
            .as_ref()
            .ok_or(CameraFailure::Unavailable)?
            .as_ref()
            .map_err(Clone::clone)?;
        cameras
            .iter()
            .find(|camera| Some(&camera.name) == self.camera.as_ref())
            .or(cameras.first())
            .ok_or(CameraFailure::Unavailable)
    }

    fn save_settings(&self) -> Task<Message> {
        let path = self.settings_path.clone();
        let display = self.animation.settings().clone();
        Task::future(async move {
            match tokio::task::spawn_blocking(move || {
                GlobalSettings::update_airgap_display(&path, &display)
            })
            .await
            {
                Ok(Ok(())) => {}
                Ok(Err(e)) => log::warn!("could not save the display settings: {e}"),
                Err(e) => log::warn!("could not save the display settings: {e}"),
            }
        })
        .discard()
    }

    fn stop_camera(&mut self) {
        self.scanner = None;
    }

    fn finish(&mut self, outcome: AirgapOutcome) {
        self.stop_camera();
        self.phase = Phase::Done;
        self.outcome = Some(outcome);
    }
}

fn request_id() -> RequestId {
    loop {
        let mut id = [0u8; REQUEST_ID_LEN];
        getrandom::fill(&mut id).expect("the OS random source is required");
        let id = RequestId(id);
        if id != RequestId::UNREADABLE_REQUEST {
            return id;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use liana::miniscript::bitcoin::Network;
    use liana_ui::Variant;

    use crate::{
        airgap::{camera::CameraFailure, device::get_keys, error::Error},
        app::state::airgap::{AirgapModal, Message, Phase},
        dir::LianaDirectory,
    };

    fn scanned_with(failure: CameraFailure) -> AirgapModal {
        let datadir = LianaDirectory::new(PathBuf::new());
        let (mut modal, _) = AirgapModal::new(
            None,
            String::new(),
            get_keys(Network::Bitcoin),
            &datadir,
            Variant::Liana,
        )
        .unwrap();
        let _ = modal.update(Message::Cameras(Err(failure)));
        let _ = modal.update(Message::Scan);
        modal
    }

    #[test]
    fn a_refused_camera_shows_the_permission_modal() {
        let modal = scanned_with(CameraFailure::PermissionDenied);
        assert_eq!(modal.phase, Phase::CameraRefused);
        assert!(modal.error.is_none());
    }

    #[test]
    fn another_camera_failure_keeps_the_warning() {
        let modal = scanned_with(CameraFailure::Busy);
        assert_eq!(modal.phase, Phase::ShowRequest);
        assert!(matches!(
            modal.error,
            Some(Error::Camera(CameraFailure::Busy))
        ));
    }

    #[test]
    fn going_back_from_the_permission_modal_shows_the_request() {
        let mut modal = scanned_with(CameraFailure::PermissionDenied);
        let _ = modal.update(Message::Back);
        assert_eq!(modal.phase, Phase::ShowRequest);
    }

    #[test]
    fn cameras_listed_after_going_back_do_not_start_the_scan() {
        let mut modal = scanned_with(CameraFailure::PermissionDenied);
        let _ = modal.update(Message::RetryCamera);
        let _ = modal.update(Message::Back);
        let _ = modal.update(Message::RetriedCameras(Ok(Vec::new())));
        assert_eq!(modal.phase, Phase::ShowRequest);
        assert!(modal.error.is_none());
    }
}
