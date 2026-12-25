use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum TranslationState {
    Stopped,
    Starting,
    Running,
    Paused,
    Failed,
}

impl TranslationState {
    /// A session the user considers open, whether or not audio is flowing yet.
    pub(super) fn is_active(self) -> bool {
        matches!(self, Self::Starting | Self::Running | Self::Paused)
    }

    /// A session there is something to stop: one that failed still holds its subtitles
    /// and its record, and comes back like a paused one.
    pub(super) fn is_open(self) -> bool {
        self != Self::Stopped
    }

    /// Whether audio is being translated right now. Narrower than [`is_active`]: a paused
    /// session is still a session, but nothing is being captured or billed.
    pub(super) fn is_translating(self) -> bool {
        matches!(self, Self::Running)
    }

    /// Folds the open routes into the session state. Pausing is the user's own decision, so
    /// no route may override it, and a session with no routes yet keeps the state it has.
    pub(super) fn aggregated(self, routes: &[RouteState]) -> Self {
        if self == Self::Paused || routes.is_empty() {
            return self;
        }
        let states = || routes.iter().copied();
        if states().any(|state| matches!(state, RouteState::Live | RouteState::Reconfiguring)) {
            Self::Running
        } else if states()
            .any(|state| matches!(state, RouteState::Connecting | RouteState::Reconnecting))
        {
            Self::Starting
        } else if states().all(|state| state == RouteState::Failed) {
            Self::Failed
        } else {
            self
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum RouteState {
    Stopped,
    Connecting,
    /// Rebuilding after a settings change while the previous session still runs.
    Reconfiguring,
    Reconnecting,
    Live,
    Failed,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_working_route_carries_the_session() {
        assert_eq!(
            TranslationState::Starting.aggregated(&[RouteState::Live, RouteState::Failed]),
            TranslationState::Running
        );
        assert_eq!(
            TranslationState::Running.aggregated(&[RouteState::Reconnecting, RouteState::Failed]),
            TranslationState::Starting
        );
    }

    #[test]
    fn only_an_entirely_failed_set_fails_the_session() {
        assert_eq!(
            TranslationState::Running.aggregated(&[RouteState::Failed, RouteState::Failed]),
            TranslationState::Failed
        );
        assert_eq!(
            TranslationState::Running.aggregated(&[RouteState::Failed, RouteState::Stopped]),
            TranslationState::Running
        );
    }

    #[test]
    fn a_failed_session_is_there_to_stop_but_locks_nothing() {
        assert!(TranslationState::Failed.is_open());
        assert!(!TranslationState::Failed.is_active());
        assert!(!TranslationState::Stopped.is_open());
    }

    #[test]
    fn a_paused_session_ignores_its_routes() {
        assert_eq!(
            TranslationState::Paused.aggregated(&[RouteState::Live]),
            TranslationState::Paused
        );
    }

    #[test]
    fn no_open_routes_leaves_the_state_alone() {
        assert_eq!(
            TranslationState::Starting.aggregated(&[]),
            TranslationState::Starting
        );
    }
}
