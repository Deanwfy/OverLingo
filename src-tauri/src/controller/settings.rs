use super::model::{OverlaySettingsPatch, Place, QwenSettingsPatch, RouteSettingsPatch};
use super::{enabled_route_ids, route_config, route_config_mut, Action, ControllerActor};
use crate::app_config::{is_overlay_layout, normalize_overlay, ApplicationReference, RouteConfig};
use crate::audio::capture;
use crate::translators::{
    engine_of, ready_engines, route_blocker, route_config_error, route_needs, Blocker, Machine,
};
use tauri::Manager;

impl ControllerActor {
    pub(super) fn route_config(&self, route_id: &str) -> Option<&RouteConfig> {
        route_config(&self.config, route_id)
    }

    pub(super) fn route_config_error(&self, route_id: &str) -> Option<&'static str> {
        let route = self.route_config(route_id)?;
        route_config_error(route)
    }

    /// The languages a route in use still needs downloaded.
    pub(super) fn route_needs(&self, route_id: &str) -> Vec<String> {
        self.route_config(route_id)
            .filter(|route| route.enabled)
            .map(|route| route_needs(route, &self.assets))
            .unwrap_or_default()
    }

    pub(super) fn enabled_route_ids(&self) -> Vec<&'static str> {
        enabled_route_ids(&self.config)
    }

    /// The bundle id system audio is scoped to, or `None` for everything.
    pub(super) fn captured_application(&self) -> Option<String> {
        let system = &self.config.audio.system;
        (system.scope == "application")
            .then(|| {
                system
                    .application
                    .as_ref()
                    .map(|application| application.bundle_id.clone())
            })
            .flatten()
    }

    pub(super) fn update_overlay_settings(&mut self, patch: OverlaySettingsPatch) {
        let overlay = &mut self.config.overlay;
        if let Some(opacity) = patch.opacity.filter(|value| value.is_finite()) {
            overlay.opacity = opacity;
        }
        if let Some(font_scale) = patch.font_scale.filter(|value| value.is_finite()) {
            overlay.font_scale = font_scale;
        }
        if let Some(always_on_top) = patch.always_on_top {
            overlay.always_on_top = always_on_top;
        }
        if let Some(click_through) = patch.click_through {
            overlay.click_through = click_through;
        }
        if let Some(show_original) = patch.show_original {
            overlay.show_original = show_original;
        }
        if let Some(show_translation) = patch.show_translation {
            overlay.show_translation = show_translation;
        }
        if let Some(layout) = patch.layout.filter(|value| is_overlay_layout(value)) {
            overlay.layout = layout;
        }
        if let Some(frame) = patch.frame {
            overlay.frame = Some(frame);
        }
        normalize_overlay(overlay);
        if patch.always_on_top.is_some() || patch.click_through.is_some() {
            self.apply_overlay_window_flags();
        }
        self.schedule_save();
        self.publish();
    }

    pub(super) fn update_route_enabled(&mut self, route_id: &str, enabled: bool) {
        // The last remaining source cannot be turned off; there would be nothing to translate.
        if !enabled && self.enabled_route_ids() == [route_id] {
            return;
        }
        let Some(route) = route_config_mut(&mut self.config, route_id) else {
            return;
        };
        route.enabled = enabled;
        self.save_config();
        self.reconfigure_if_active();
        self.publish();
    }

    pub(super) fn update_route_settings(&mut self, route_id: &str, patch: RouteSettingsPatch) {
        let Some(route) = route_config_mut(&mut self.config, route_id) else {
            return;
        };
        let model = patch.model.unwrap_or_else(|| route.model.clone());
        let source = patch
            .source_language
            .unwrap_or_else(|| route.source_language.clone());
        let target = patch
            .target_language
            .unwrap_or_else(|| route.target_language.clone());
        // The model picks the provider, so an unknown one is rejected rather than guessed at;
        // an empty one is a route still waiting for its translator.
        // A language the model cannot handle is stored anyway: the user needs to be able to
        // change translator and language in either order, and only the combination matters.
        let engine = match engine_of(&model) {
            Some(engine) => engine,
            None if model.is_empty() => "",
            None => return,
        };
        route.engine = engine.into();
        route.model = model;
        route.source_language = source;
        route.target_language = target;
        self.save_config();
        self.reconfigure_if_active();
        self.publish();
    }

    /// A key was saved or cleared, or an engine's assets changed. A route that was held
    /// back by what was missing takes its settings now.
    pub(super) fn readiness_changed(&mut self) {
        if self.settle_routes() {
            self.save_config();
        }
        self.reconfigure_if_active();
        self.publish();
    }

    /// Run after every change to a key, to an engine's settings or to its assets, and once
    /// at launch. Says whether a route changed.
    pub(super) fn settle_routes(&mut self) -> bool {
        let ready = self
            .with_machine(|machine| ready_engines(&self.config, machine))
            .unwrap_or_default();
        let was_ready = std::mem::replace(&mut self.ready_engines, ready);
        self.config.follow_ready(&was_ready, &self.ready_engines)
    }

    pub(super) fn update_qwen_settings(&mut self, patch: QwenSettingsPatch) {
        if let Some(region) = patch.region {
            if crate::translators::qwen_region(&region).is_none() {
                return;
            }
            self.config.qwen.region = region;
        }
        if let Some(workspace_id) = patch.workspace_id {
            self.config.qwen.workspace_id = workspace_id.trim().into();
        }
        self.settle_routes();
        self.save_config();
        self.reconfigure_if_active();
        self.publish();
    }

    pub(super) fn update_locale(&mut self, locale: &str) {
        if !crate::app_config::is_supported_locale(locale) {
            return;
        }
        self.config.locale = locale.into();
        self.save_config();
        self.publish();
    }

    pub(super) fn update_capture(&mut self, bundle_id: String) {
        let system = &mut self.config.audio.system;
        if bundle_id == "all" {
            system.scope = "all".into();
            system.application = None;
        } else if let Some(application) = self
            .capture_applications
            .iter()
            .find(|application| application.bundle_id == bundle_id)
        {
            system.scope = "application".into();
            system.application = Some(ApplicationReference {
                bundle_id: application.bundle_id.clone(),
                name: application.name.clone(),
            });
        } else {
            return;
        }
        self.save_config();
        self.reconfigure_if_active();
        self.publish();
    }

    pub(super) fn update_microphone_device(&mut self, device: String) {
        let microphone = &mut self.config.audio.microphone;
        if device == "default" {
            microphone.device = None;
        } else if self.capture_microphones.iter().any(|name| name == &device) {
            microphone.device = Some(device);
        } else {
            return;
        }
        self.save_config();
        self.reconfigure_if_active();
        self.publish();
    }

    pub(super) fn load_capture_options(&mut self) {
        if self.capture_loading {
            return;
        }
        self.capture_loading = true;
        self.publish();
        let sender = self.sender.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let result = capture::list_capturable_applications()
                .map(|applications| (applications, capture::list_input_devices()));
            let _ = sender.send(Action::CaptureOptionsLoaded(result));
        });
    }

    pub(super) fn apply_overlay_window_flags(&self) {
        let Some(overlay) = self.app.get_webview_window("overlay") else {
            return;
        };
        let _ = overlay.set_always_on_top(self.config.overlay.always_on_top);
        crate::shell::overlay_chrome::set_always_on_top(
            &self.app,
            self.config.overlay.always_on_top,
        );
        crate::shell::overlay_pointer::apply(
            &self.app,
            self.overlay_visible,
            self.config.overlay.click_through,
        );
    }

    pub(super) fn set_overlay_visible(&mut self, visible: bool, persist: bool) {
        self.overlay_visible = visible;
        self.config.overlay.enabled = visible;
        if visible {
            crate::shell::overlay_frame::reconcile(&self.app, self.config.overlay.frame);
        }
        if let Some(overlay) = self.app.get_webview_window("overlay") {
            let _ = if visible {
                overlay.show()
            } else {
                overlay.hide()
            };
        }
        crate::shell::overlay_chrome::set_visible(&self.app, visible);
        self.apply_overlay_window_flags();
        if persist {
            self.save_config();
        }
        self.publish();
    }

    /// What blocks a session start, if anything: its code, and where it is put right.
    pub(super) fn start_blocker(&self) -> Option<(&'static str, Place)> {
        let enabled = self.enabled_route_ids();
        if enabled.is_empty() {
            return Some(("chooseAudioSource", Place::Route(None)));
        }
        self.with_machine(|machine| {
            enabled.into_iter().find_map(|route_id| {
                let route = self.route_config(route_id)?;
                Some(match route_blocker(route, &self.config, machine)? {
                    Blocker::Route(code) => (code, Place::Route(Some(route_id))),
                    Blocker::NoTranslator => ("noTranslator", Place::Translators),
                    Blocker::Assets => ("languagePackMissing", Place::Route(Some(route_id))),
                })
            })
        })
        .flatten()
    }

    /// Reads the stored keys beside the known assets, or `None` when the keys cannot be
    /// reached.
    fn with_machine<T>(&self, read: impl FnOnce(&Machine) -> T) -> Option<T> {
        self.with_credentials(|credentials| {
            read(&Machine {
                credentials,
                assets: &self.assets,
            })
        })
    }

    /// Opens the subtitle panel, bringing the subtitle box back first if it was hidden.
    pub(super) fn show_overlay_panel(&mut self) {
        if !self.overlay_visible {
            self.set_overlay_visible(true, true);
        }
        self.load_capture_options();
        crate::shell::overlay_chrome::set_overlay_panel(
            self.app.clone(),
            Some(crate::shell::overlay_chrome::Panel::Translation),
        );
    }

    pub(super) fn save_config(&mut self) {
        let saved = self.config.clone().normalized();
        match saved.save(&self.app) {
            Ok(()) => self.config = saved,
            Err(error) => self.set_notice(error),
        }
    }
}
