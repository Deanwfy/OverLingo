use crate::app_config::{AppConfig, RouteConfig};
use crate::audio::CapturableApplication;
use crate::geometry::Rect;
use crate::providers::process::Status;
use crate::providers::Failure;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use tokio::sync::mpsc;

mod assets;
mod journal;
mod model;
mod provider;
mod route;
mod session;
mod settings;
mod snapshot;
mod state;
mod transcript;

use assets::AssetWork;
use journal::Journal;
use model::{
    ControllerNotice, ControllerSnapshot, OverlaySettingsPatch, Place, TranslationCommand,
};
use provider::Event as ProviderEvent;
use route::{ActiveRoute, Draining};
use state::TranslationState;
use transcript::TranscriptTurn;

pub use model::ControllerRequest;

const SYSTEM_ROUTE: &str = "system";
const MICROPHONE_ROUTE: &str = "microphone";
const ROUTE_IDS: [&str; 2] = [SYSTEM_ROUTE, MICROPHONE_ROUTE];

/// Managed before the windows exist, since their pages subscribe as soon as they load,
/// which can be while setup is still busy; the actor is started once setup has what it
/// needs, and anything sent before then waits in the channel.
#[derive(Clone)]
pub struct AppController {
    sender: mpsc::UnboundedSender<Action>,
    /// `None` until the actor's first publish, which reaches every surface subscribed so far.
    snapshot: Arc<Mutex<Option<ControllerSnapshot>>>,
    subscribers: Arc<Mutex<HashMap<String, Channel<ControllerSnapshot>>>>,
}

impl AppController {
    pub fn new() -> (Self, mpsc::UnboundedReceiver<Action>) {
        let (sender, receiver) = mpsc::unbounded_channel();
        let controller = Self {
            sender,
            snapshot: Arc::new(Mutex::new(None)),
            subscribers: Arc::new(Mutex::new(HashMap::new())),
        };
        (controller, receiver)
    }

    pub fn start(
        &self,
        app: AppHandle,
        config: AppConfig,
        receiver: mpsc::UnboundedReceiver<Action>,
    ) {
        let actor = ControllerActor::new(
            app,
            config,
            self.sender.clone(),
            self.snapshot.clone(),
            self.subscribers.clone(),
        );
        tauri::async_runtime::spawn(actor.run(receiver));
    }

    /// The user finished dragging the subtitle box.
    pub fn overlay_frame_changed(&self, frame: Rect) {
        let _ = self.sender.send(Action::OverlayFrame(frame));
    }

    #[cfg(target_os = "macos")]
    pub fn overlay_frame(&self) -> Option<Rect> {
        self.snapshot
            .lock()
            .ok()
            .and_then(|snapshot| snapshot.as_ref()?.config.frame)
    }

    pub fn request(&self, request: ControllerRequest) -> Result<(), String> {
        self.sender
            .send(Action::Request(request))
            .map_err(|_| "Application controller is unavailable".into())
    }

    /// Surfaces pick up the new set of usable translators, and the routes follow it.
    pub fn credentials_changed(&self) {
        let _ = self.sender.send(Action::CredentialsChanged);
    }

    fn subscribe(
        &self,
        surface: String,
        on_event: Channel<ControllerSnapshot>,
    ) -> Result<(), String> {
        let snapshot = self
            .snapshot
            .lock()
            .map_err(|error| error.to_string())?
            .clone();
        if let Some(snapshot) = snapshot {
            on_event.send(snapshot).map_err(|error| error.to_string())?;
        }
        self.subscribers
            .lock()
            .map_err(|error| error.to_string())?
            .insert(surface, on_event);
        Ok(())
    }
}

#[tauri::command]
pub fn controller_action(
    request: ControllerRequest,
    controller: State<'_, AppController>,
) -> Result<(), String> {
    controller.request(request)
}

#[tauri::command]
pub fn subscribe_controller(
    surface: String,
    on_event: Channel<ControllerSnapshot>,
    controller: State<'_, AppController>,
) -> Result<(), String> {
    if !matches!(surface.as_str(), "main" | "overlay" | "toolbar" | "panel") {
        return Err("Invalid controller surface".into());
    }
    controller.subscribe(surface, on_event)
}

pub(crate) enum Action {
    Request(ControllerRequest),
    Provider {
        route_id: String,
        token: u64,
        event: ProviderEvent,
    },
    AudioFailed {
        route_id: String,
        token: u64,
        error: String,
    },
    CaptureStarted {
        route_id: String,
        token: u64,
        result: Result<(), String>,
    },
    Reconnect {
        route_id: String,
        retry: u64,
    },
    Flush {
        route_id: String,
        token: u64,
        version: u64,
    },
    CaptureOptionsLoaded(Result<(Vec<CapturableApplication>, Vec<String>), String>),
    CredentialsChanged,
    Assets {
        engine: &'static str,
        status: Result<Status, Failure>,
        /// The answer to the controller's own question, not one a task asked for itself.
        asked: bool,
    },
    AssetProgress {
        engine: &'static str,
        language: String,
        fraction: f64,
    },
    AssetInstalled {
        engine: &'static str,
        language: String,
        result: Result<(), Failure>,
    },
    AssetRemoved {
        engine: &'static str,
        language: String,
        result: Result<(), Failure>,
    },
    TranslationSheetClosed {
        engine: &'static str,
        language: String,
        result: Result<(), Failure>,
    },
    TranslationArriving {
        engine: &'static str,
        language: String,
        arriving: bool,
    },
    SaveConfig(u64),
    OverlayFrame(Rect),
}

/// Owns all mutable session state. Every mutation arrives as an `Action` on one channel,
/// so nothing here needs locking and the ordering of route events is deterministic.
struct ControllerActor {
    app: AppHandle,
    sender: mpsc::UnboundedSender<Action>,
    snapshot: Arc<Mutex<Option<ControllerSnapshot>>>,
    subscribers: Arc<Mutex<HashMap<String, Channel<ControllerSnapshot>>>>,
    config: AppConfig,
    translation_state: TranslationState,
    overlay_visible: bool,
    routes: HashMap<String, ActiveRoute>,
    draining: Vec<Draining>,
    turns: HashMap<String, Vec<TranscriptTurn>>,
    capture_applications: Vec<CapturableApplication>,
    capture_microphones: Vec<String>,
    capture_loading: bool,
    journal: Option<Journal>,
    /// Hands out the tokens that let stale provider, capture and retry callbacks be ignored.
    sequence: u64,
    save_generation: u64,
    /// Which engines can dial, as `settle_routes` last found them.
    ready_engines: HashMap<String, bool>,
    /// What each engine that installs assets last said it has; `None` until it answers.
    assets: HashMap<String, Option<Status>>,
    asset_work: HashMap<&'static str, AssetWork>,
    /// The number of the last refused start, until that start would go through.
    refused_start: Option<u64>,
    /// A start is held until the engines have said again what the machine has.
    start_waiting: bool,
    notice: Option<ControllerNotice>,
}

impl ControllerActor {
    fn new(
        app: AppHandle,
        config: AppConfig,
        sender: mpsc::UnboundedSender<Action>,
        snapshot: Arc<Mutex<Option<ControllerSnapshot>>>,
        subscribers: Arc<Mutex<HashMap<String, Channel<ControllerSnapshot>>>>,
    ) -> Self {
        Self {
            app,
            sender,
            snapshot,
            subscribers,
            config,
            translation_state: TranslationState::Stopped,
            overlay_visible: false,
            routes: HashMap::new(),
            draining: Vec::new(),
            turns: HashMap::new(),
            capture_applications: Vec::new(),
            capture_microphones: Vec::new(),
            capture_loading: false,
            journal: None,
            sequence: 0,
            save_generation: 0,
            ready_engines: HashMap::new(),
            assets: crate::translators::asset_engines()
                .map(|engine| (engine.to_owned(), None))
                .collect(),
            asset_work: HashMap::new(),
            refused_start: None,
            start_waiting: false,
            notice: None,
        }
    }

    async fn run(mut self, mut receiver: mpsc::UnboundedReceiver<Action>) {
        // What can start may have changed while the app was not running.
        if self.settle_routes() {
            self.save_config();
        }
        self.refresh_assets();
        // The box comes back if it was showing at the last quit.
        if self.config.overlay.enabled {
            self.set_overlay_visible(true, false);
        }
        self.publish();
        while let Some(action) = receiver.recv().await {
            match action {
                Action::Request(request) => self.handle_request(request),
                Action::Provider {
                    route_id,
                    token,
                    event,
                } => self.handle_provider_event(&route_id, token, event),
                Action::AudioFailed {
                    route_id,
                    token,
                    error,
                } => self.fail_capture(&route_id, token, error),
                Action::CaptureStarted {
                    route_id,
                    token,
                    result,
                } => self.capture_started(&route_id, token, result),
                Action::Reconnect { route_id, retry } => self.reconnect(&route_id, retry),
                Action::Flush {
                    route_id,
                    token,
                    version,
                } => self.flush_route(&route_id, token, version),
                Action::CaptureOptionsLoaded(result) => {
                    self.capture_loading = false;
                    match result {
                        Ok((applications, microphones)) => {
                            self.capture_applications = applications;
                            self.capture_microphones = microphones;
                        }
                        Err(error) => self.set_notice(error),
                    }
                    self.publish();
                }
                Action::CredentialsChanged => self.readiness_changed(),
                Action::Assets {
                    engine,
                    status,
                    asked,
                } => self.assets_loaded(engine, status, asked),
                Action::AssetProgress {
                    engine,
                    language,
                    fraction,
                } => self.asset_progress(engine, &language, fraction),
                Action::AssetInstalled {
                    engine,
                    language,
                    result,
                } => self.asset_installed(engine, &language, result),
                Action::AssetRemoved {
                    engine,
                    language,
                    result,
                } => self.asset_removed(engine, &language, result),
                Action::TranslationSheetClosed {
                    engine,
                    language,
                    result,
                } => self.translation_sheet_closed(engine, language, result),
                Action::TranslationArriving {
                    engine,
                    language,
                    arriving,
                } => self.translation_arriving(engine, language, arriving),
                Action::SaveConfig(generation) => {
                    if generation == self.save_generation {
                        self.save_config();
                    }
                }
                Action::OverlayFrame(frame) => {
                    self.update_overlay_settings(OverlaySettingsPatch::frame(frame))
                }
            }
        }
    }

    fn handle_request(&mut self, request: ControllerRequest) {
        match request {
            ControllerRequest::Translation { command } => match command {
                TranslationCommand::Start => self.start_translation(),
                TranslationCommand::Stop => self.stop_translation(),
                TranslationCommand::Pause => self.pause_translation(),
                TranslationCommand::Resume => self.resume_translation(),
            },
            ControllerRequest::ToggleTranslation => {
                if self.translation_state.is_open() {
                    self.stop_translation();
                } else {
                    self.start_translation();
                }
            }
            ControllerRequest::ToggleOverlay => {
                self.set_overlay_visible(!self.overlay_visible, true)
            }
            ControllerRequest::ShowOverlay { visible } => self.set_overlay_visible(visible, true),
            ControllerRequest::Hide => self.set_overlay_visible(false, true),
            ControllerRequest::Settings { patch } => self.update_overlay_settings(patch),
            ControllerRequest::Route { route_id, enabled } => {
                self.update_route_enabled(&route_id, enabled)
            }
            ControllerRequest::RetryRoute { route_id } => self.retry_route(&route_id),
            ControllerRequest::RouteSettings { route_id, patch } => {
                self.update_route_settings(&route_id, patch)
            }
            ControllerRequest::QwenSettings { patch } => self.update_qwen_settings(patch),
            ControllerRequest::Locale { locale } => self.update_locale(&locale),
            ControllerRequest::Capture { bundle_id } => self.update_capture(bundle_id),
            ControllerRequest::MicrophoneDevice { device } => self.update_microphone_device(device),
            ControllerRequest::RequestCaptureOptions => self.load_capture_options(),
            request @ (ControllerRequest::RefreshAssets
            | ControllerRequest::InstallAsset { .. }
            | ControllerRequest::RemovePack { .. }
            | ControllerRequest::CancelAsset { .. }
            | ControllerRequest::DownloadTranslation { .. }) => self.handle_asset_request(request),
            ControllerRequest::Exit => {
                self.shut_down();
                crate::exit_now(&self.app);
            }
            ControllerRequest::Restart => {
                self.shut_down();
                self.app.restart();
            }
        }
    }

    /// Everything a session leaves behind, put away before the process goes.
    fn shut_down(&mut self) {
        self.stop_translation();
        // No time left to hear the sessions out.
        self.close_record();
        self.save_config();
    }

    fn start_translation(&mut self) {
        self.start(true);
    }

    /// With `ask`, a start that only lacks language packs first hears the engines again:
    /// what they last said may be older than a download.
    fn start(&mut self, ask: bool) {
        if self.translation_state.is_active() {
            return;
        }
        if let Some((code, place)) = self.start_blocker() {
            if ask && code == "languagePackMissing" {
                self.start_waiting = true;
                self.refresh_assets();
                return;
            }
            self.refused_start = Some(self.next_sequence());
            match place {
                Place::Route(_) => self.show_overlay_panel(),
                Place::Translators => {
                    let _ = crate::shell::show_settings(&self.app);
                }
            }
            self.publish();
            return;
        }

        // Whatever ran before ends here, failed or not, and its record is closed out.
        self.stop_routes();
        let save_error = self.close_journal().err();
        self.turns.clear();
        self.notice = None;
        self.translation_state = TranslationState::Starting;
        self.journal = Some(Journal::new(&self.config));
        self.open_enabled_routes();
        self.set_overlay_visible(true, true);
        if let Some(error) = save_error {
            self.set_notice(error);
        }
        self.publish();
    }

    /// The only way a journal leaves the actor. Returns whether there was anything to
    /// write, or the error that kept it from being written.
    fn close_journal(&mut self) -> Result<bool, String> {
        // Whatever a stopping session has said so far belongs in this record, not the next.
        for session in std::mem::take(&mut self.draining) {
            self.settle(session);
        }
        let Some(mut journal) = self.journal.take() else {
            return Ok(false);
        };
        journal.finish();
        journal.persist(&self.app)
    }

    fn stop_translation(&mut self) {
        if !self.translation_state.is_open() && self.routes.is_empty() {
            return;
        }
        self.stop_routes();
        self.translation_state = TranslationState::Stopped;
        self.finish_removals();
        self.turns.clear();
        if let Some(journal) = self.journal.as_mut() {
            journal.finish();
        }
        if self.draining.is_empty() {
            self.close_record();
        } else if let Some(journal) = self.journal.as_mut() {
            // The sessions are still heard out, but quietly: every turn so far is on disk
            // (written once more here to be sure), so the record is said to be saved at
            // the press, and the end of the last sentence joins it when it arrives.
            if journal.persist(&self.app) == Ok(true) {
                journal.announced = true;
                crate::shell::overlay_chrome::announce_record(&self.app, true);
            }
        }
        self.publish();
    }

    /// Ends a stopped session's record once nothing more can be added to it.
    pub(super) fn close_record(&mut self) {
        let announced = self
            .journal
            .as_ref()
            .is_some_and(|journal| journal.announced);
        let closed = self.close_journal();
        // A record already said to be saved takes its last words in silence, written or not.
        if announced {
            return;
        }
        match closed {
            // An empty session leaves no record to speak of.
            Ok(false) => {}
            Ok(true) => crate::shell::overlay_chrome::announce_record(&self.app, true),
            Err(error) => {
                crate::shell::overlay_chrome::announce_record(&self.app, false);
                self.set_notice(error);
            }
        }
    }

    fn pause_translation(&mut self) {
        if self.translation_state != TranslationState::Running {
            return;
        }
        self.stop_routes();
        self.translation_state = TranslationState::Paused;
        self.publish();
    }

    fn resume_translation(&mut self) {
        match self.translation_state {
            TranslationState::Paused => {
                self.translation_state = TranslationState::Starting;
                self.open_enabled_routes();
            }
            // Every route gave up: each is tried again, as by its own retry.
            TranslationState::Failed => {
                for route_id in ROUTE_IDS {
                    self.retry_route(route_id);
                }
                self.sync_translation_state();
            }
            _ => return,
        }
        self.publish();
    }

    fn open_enabled_routes(&mut self) {
        for route_id in self.enabled_route_ids() {
            self.open_route(route_id);
        }
    }

    /// Slider drags patch the config many times a second; the file is written once they settle.
    fn schedule_save(&mut self) {
        self.save_generation = self.save_generation.wrapping_add(1);
        let sender = self.sender.clone();
        let generation = self.save_generation;
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            let _ = sender.send(Action::SaveConfig(generation));
        });
    }

    fn next_sequence(&mut self) -> u64 {
        self.sequence = self.sequence.wrapping_add(1);
        self.sequence
    }

    fn set_notice(&mut self, failure: impl Into<Failure>) {
        let id = self.next_sequence();
        let failure = failure.into();
        self.notice = Some(ControllerNotice { id, failure });
    }
}

fn route_config<'a>(config: &'a AppConfig, route_id: &str) -> Option<&'a RouteConfig> {
    match route_id {
        SYSTEM_ROUTE => Some(&config.routes.system),
        MICROPHONE_ROUTE => Some(&config.routes.microphone),
        _ => None,
    }
}

fn route_config_mut<'a>(config: &'a mut AppConfig, route_id: &str) -> Option<&'a mut RouteConfig> {
    match route_id {
        SYSTEM_ROUTE => Some(&mut config.routes.system),
        MICROPHONE_ROUTE => Some(&mut config.routes.microphone),
        _ => None,
    }
}

fn enabled_route_ids(config: &AppConfig) -> Vec<&'static str> {
    ROUTE_IDS
        .into_iter()
        .filter(|route_id| route_config(config, route_id).is_some_and(|route| route.enabled))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::model::StartBlock;
    use super::*;

    #[test]
    fn accepts_frontend_route_settings_contract() {
        let request: ControllerRequest = serde_json::from_value(serde_json::json!({
            "type": "routeSettings",
            "routeId": "system",
            "patch": { "sourceLanguage": "ja", "targetLanguage": "ko" }
        }))
        .unwrap();
        let ControllerRequest::RouteSettings { route_id, patch } = request else {
            panic!("unexpected request");
        };
        assert_eq!(route_id, "system");
        assert_eq!(patch.source_language.as_deref(), Some("ja"));
        assert_eq!(patch.target_language.as_deref(), Some("ko"));
    }

    #[test]
    fn a_refused_start_names_its_place_beside_the_code() {
        let block = |code, place| {
            serde_json::to_value(StartBlock {
                attempt: 7,
                code,
                place,
            })
            .unwrap()
        };
        assert_eq!(
            block("chooseTranslator", Place::Route(Some(SYSTEM_ROUTE))),
            serde_json::json!({
                "attempt": 7, "code": "chooseTranslator", "place": "route", "id": "system"
            })
        );
        assert_eq!(
            block("noTranslator", Place::Translators),
            serde_json::json!({ "attempt": 7, "code": "noTranslator", "place": "translators" })
        );
    }

    #[test]
    fn accepts_frontend_capture_contract() {
        let request: ControllerRequest = serde_json::from_value(serde_json::json!({
            "type": "capture",
            "bundleId": "us.zoom.xos"
        }))
        .unwrap();
        let ControllerRequest::Capture { bundle_id } = request else {
            panic!("unexpected request");
        };
        assert_eq!(bundle_id, "us.zoom.xos");
    }
}
