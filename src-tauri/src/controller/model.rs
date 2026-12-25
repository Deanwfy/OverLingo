use super::state::{RouteState, TranslationState};
use super::transcript::{TranscriptDraft, TranscriptTurn};
use crate::app_config::{AudioConfig, OverlayConfig, QwenConfig, RouteConfig};
use crate::audio::CapturableApplication;
use crate::geometry::Rect;
use crate::providers::process::Status;
use crate::providers::Failure;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ControllerRequest {
    Translation {
        command: TranslationCommand,
    },
    ToggleTranslation,
    ToggleOverlay,
    ShowOverlay {
        visible: bool,
    },
    Hide,
    Settings {
        patch: OverlaySettingsPatch,
    },
    Route {
        route_id: String,
        enabled: bool,
    },
    RouteSettings {
        route_id: String,
        patch: RouteSettingsPatch,
    },
    RetryRoute {
        route_id: String,
    },
    QwenSettings {
        patch: QwenSettingsPatch,
    },
    Locale {
        locale: String,
    },
    Capture {
        bundle_id: String,
    },
    MicrophoneDevice {
        device: String,
    },
    RequestCaptureOptions,
    /// Ask the engines that install assets what the machine has now.
    RefreshAssets,
    /// Install what an engine needs to recognise a language.
    InstallAsset {
        engine: String,
        language: String,
    },
    /// Remove what the app holds of an engine's pack for a language.
    RemovePack {
        engine: String,
        language: String,
    },
    /// Stop installing an engine's recognition asset for a language.
    CancelAsset {
        engine: String,
        language: String,
    },
    /// Open the system's download sheet for a translation language; the window around it
    /// is worded by the interface, in its language.
    DownloadTranslation {
        engine: String,
        language: String,
        prompt: String,
    },
    Exit,
    /// Quit the way `Exit` does, then come back: the installed update takes effect.
    Restart,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TranslationCommand {
    Start,
    Stop,
    Pause,
    Resume,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OverlaySettingsPatch {
    pub(super) opacity: Option<f64>,
    pub(super) font_scale: Option<f64>,
    pub(super) always_on_top: Option<bool>,
    pub(super) click_through: Option<bool>,
    pub(super) show_original: Option<bool>,
    pub(super) show_translation: Option<bool>,
    pub(super) layout: Option<String>,
    pub(super) frame: Option<Rect>,
}

impl OverlaySettingsPatch {
    pub(super) fn frame(frame: Rect) -> Self {
        Self {
            frame: Some(frame),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RouteSettingsPatch {
    pub(super) model: Option<String>,
    pub(super) source_language: Option<String>,
    pub(super) target_language: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct QwenSettingsPatch {
    pub(super) region: Option<String>,
    pub(super) workspace_id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ControllerSnapshot {
    pub(super) locale: String,
    pub(super) preferred_locale: String,
    pub(super) translation_state: TranslationState,
    pub(super) overlay_visible: bool,
    pub(super) config: OverlayConfig,
    pub(super) audio: AudioConfig,
    pub(super) qwen: QwenConfig,
    pub(super) capture: CaptureSnapshot,
    pub(super) ready_engines: HashMap<String, bool>,
    /// By engine, for those that install assets and belong on this platform.
    pub(super) assets: HashMap<String, AssetSnapshot>,
    pub(super) routes: HashMap<String, RouteSnapshot>,
    pub(super) start_block: Option<StartBlock>,
    pub(super) notice: Option<ControllerNotice>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AssetSnapshot {
    /// `None` until the engine has answered.
    pub(super) status: Option<Status>,
    /// Language → how far its recognition asset is, as a fraction.
    pub(super) installing: HashMap<String, f64>,
    /// Languages being given up, while the engine lets go of them.
    pub(super) removing: Vec<String>,
    /// Languages whose translation the system is downloading.
    pub(super) arriving: Vec<String>,
    /// The system's download sheet for translation languages is open.
    pub(super) downloading: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CaptureSnapshot {
    pub(super) capabilities: CaptureCapabilities,
    pub(super) applications: Vec<CapturableApplication>,
    pub(super) microphones: Vec<String>,
    pub(super) loading: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CaptureCapabilities {
    pub(super) application_capture: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RouteSnapshot {
    pub(super) config: RouteConfig,
    pub(super) state: RouteState,
    pub(super) error: Failure,
    /// The languages it needs installed before it can start.
    pub(super) needs: Vec<String>,
    pub(super) turns: Vec<TranscriptTurn>,
    pub(super) draft: TranscriptDraft,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ControllerNotice {
    pub(super) id: u64,
    #[serde(flatten)]
    pub(super) failure: Failure,
}

/// A start that was refused: why, and where the user puts it right.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct StartBlock {
    /// Numbers the refusals, so a surface can tell another press from a republish.
    pub(super) attempt: u64,
    pub(super) code: &'static str,
    #[serde(flatten)]
    pub(super) place: Place,
}

/// Serializes as `"place": "route", "id": …` beside the code.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(tag = "place", content = "id", rename_all = "camelCase")]
pub(super) enum Place {
    /// A route's card in the subtitle panel; every card when no route is named.
    Route(Option<&'static str>),
    /// The main window's translator page.
    Translators,
}
