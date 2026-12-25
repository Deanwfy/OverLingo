use super::model::{
    CaptureCapabilities, CaptureSnapshot, ControllerSnapshot, RouteSnapshot, StartBlock,
};
use super::state::{RouteState, TranslationState};
use super::transcript::TranscriptDraft;
use super::{ControllerActor, ROUTE_IDS};
use crate::credentials::{CredentialState, CredentialStore};
use tauri::Manager;

const VISIBLE_TURNS: usize = 24;

impl ControllerActor {
    pub(super) fn publish(&mut self) {
        // A refusal stands only until the start it refused would go through, and names
        // whatever is in the way by then.
        let start_block = self.refused_start.and_then(|attempt| {
            let (code, place) = self.start_blocker()?;
            Some(StartBlock {
                attempt,
                code,
                place,
            })
        });
        if start_block.is_none() {
            self.refused_start = None;
        }
        let snapshot = self.build_snapshot(start_block);
        if let Ok(mut current) = self.snapshot.lock() {
            *current = Some(snapshot.clone());
        }
        if let Ok(mut subscribers) = self.subscribers.lock() {
            subscribers.retain(|_, channel| channel.send(snapshot.clone()).is_ok());
        }
        crate::shell::update_tray_for_app(
            &self.app,
            crate::shell::TrayPresentation {
                locale: snapshot.locale.clone(),
                translation_active: self.translation_state.is_active(),
                translation_running: self.translation_state.is_translating(),
                overlay_visible: snapshot.overlay_visible,
            },
        );
    }

    fn build_snapshot(&self, start_block: Option<StartBlock>) -> ControllerSnapshot {
        let routes = ROUTE_IDS
            .into_iter()
            .map(|route_id| {
                let active = self.routes.get(route_id);
                let turns = self
                    .turns
                    .get(route_id)
                    .map(|turns| turns[turns.len().saturating_sub(VISIBLE_TURNS)..].to_vec())
                    .unwrap_or_default();
                (
                    route_id.into(),
                    RouteSnapshot {
                        config: self.route_config(route_id).cloned().unwrap_or_default(),
                        state: active.map_or(RouteState::Stopped, |route| route.state),
                        error: active.map(|route| route.error.clone()).unwrap_or_default(),
                        needs: self.route_needs(route_id),
                        turns,
                        draft: self.visible_draft(route_id),
                    },
                )
            })
            .collect();
        ControllerSnapshot {
            locale: crate::app_config::resolve_locale(&self.config.locale),
            preferred_locale: self.config.locale.clone(),
            translation_state: self.translation_state,
            overlay_visible: self.overlay_visible,
            config: self.config.overlay.clone(),
            audio: self.config.audio.clone(),
            qwen: self.config.qwen.clone(),
            capture: CaptureSnapshot {
                capabilities: CaptureCapabilities {
                    application_capture: cfg!(target_os = "macos"),
                },
                applications: self.capture_applications.clone(),
                microphones: self.capture_microphones.clone(),
                loading: self.capture_loading,
            },
            ready_engines: self.ready_engines.clone(),
            assets: self.asset_snapshots(),
            routes,
            start_block,
            notice: self.notice.clone(),
        }
    }

    /// The sentence still being spoken. A session that was told to stop keeps showing its
    /// own until the rest arrives, so pausing never blanks the line it is about to finish.
    fn visible_draft(&self, route_id: &str) -> TranscriptDraft {
        if let Some(route) = self.routes.get(route_id) {
            return route.assembler.draft.clone();
        }
        if self.translation_state == TranslationState::Stopped {
            return TranscriptDraft::default();
        }
        self.draining
            .iter()
            .find(|session| session.route_id == route_id)
            .map(|session| session.assembler.draft.clone())
            .unwrap_or_default()
    }

    /// Reads the stored keys, or `None` when they cannot be reached.
    pub(super) fn with_credentials<T>(
        &self,
        read: impl FnOnce(&CredentialStore) -> T,
    ) -> Option<T> {
        let state = self.app.try_state::<CredentialState>()?;
        let store = state.0.lock().ok()?;
        Some(read(&store))
    }
}
