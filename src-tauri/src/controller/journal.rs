use super::{enabled_route_ids, route_config};
use crate::app_config::AppConfig;
use crate::commands::session_store::{self, Chunk, Segment, SessionData, SessionRoute};
use crate::controller::transcript::TranscriptTurn;
use chrono::{DateTime, Local, SecondsFormat, Utc};
use tauri::AppHandle;

/// Every time in a record is counted from the session's start by the wall clock, pauses
/// included: a pause saves the service's fees, it does not split the session.
pub(super) struct Journal {
    id: String,
    started_at: DateTime<Utc>,
    ended_at: Option<DateTime<Utc>>,
    config: AppConfig,
    turns: Vec<TranscriptTurn>,
    /// The user has been told this record is saved, ahead of its closing.
    pub(super) announced: bool,
}

impl Journal {
    pub(super) fn new(config: &AppConfig) -> Self {
        let started_at = Utc::now();
        Self {
            id: started_at.format("%Y%m%d-%H%M%S-%3f").to_string(),
            started_at,
            ended_at: None,
            config: config.clone(),
            turns: Vec::new(),
            announced: false,
        }
    }

    pub(super) fn add(&mut self, turn: TranscriptTurn) {
        self.turns.push(turn);
    }

    /// The stop. Asked again when the record is closed, it keeps the first.
    pub(super) fn finish(&mut self) {
        self.ended_at.get_or_insert_with(Utc::now);
    }

    fn since_start(&self, time: DateTime<Utc>) -> u64 {
        u64::try_from((time - self.started_at).num_milliseconds()).unwrap_or(0)
    }

    /// To the stop, or to the last turn: while the session is open, and when the end of
    /// a sentence arrived after the stop.
    fn duration_ms(&self) -> u64 {
        let last = self.turns.last().map(|turn| turn.ended);
        self.ended_at
            .max(last)
            .map_or(0, |end| self.since_start(end))
    }

    /// Whether there was anything to write: a session nobody spoke in leaves no record.
    pub(super) fn persist(&self, app: &AppHandle) -> Result<bool, String> {
        if self.turns.is_empty() {
            return Ok(false);
        }
        let data = self.data();
        let markdown = session_store::render_markdown(&data);
        session_store::persist_session(app, self.id.clone(), markdown, data)?;
        Ok(true)
    }

    fn data(&self) -> SessionData {
        let routes = enabled_route_ids(&self.config)
            .into_iter()
            .filter_map(|id| route_config(&self.config, id).map(|route| (id, route)))
            .map(|(id, route)| SessionRoute {
                id: id.into(),
                input: route.input.clone(),
                engine: route.engine.clone(),
                model: route.model.clone(),
                source_lang: route.source_language.clone(),
                target_lang: route.target_language.clone(),
            })
            .collect::<Vec<_>>();
        let ended_at = self.ended_at;
        let first = routes.first();
        SessionData {
            schema_version: 1,
            id: self.id.clone(),
            created_at: self.started_at.to_rfc3339_opts(SecondsFormat::Millis, true),
            ended_at: ended_at.map(|time| time.to_rfc3339_opts(SecondsFormat::Millis, true)),
            title: self
                .started_at
                .with_timezone(&Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string(),
            engine: unique_engines(&routes),
            source_lang: first.map_or(String::new(), |route| route.source_lang.clone()),
            target_lang: first.map_or(String::new(), |route| route.target_lang.clone()),
            duration_sec: self.duration_ms() / 1000,
            routes,
            chunks: vec![Chunk {
                started_at: self.started_at.to_rfc3339_opts(SecondsFormat::Millis, true),
                ended_at: ended_at.map(|time| time.to_rfc3339_opts(SecondsFormat::Millis, true)),
                segments: self
                    .turns
                    .iter()
                    .map(|turn| {
                        let start_ms = self.since_start(turn.began);
                        Segment {
                            ts: session_store::elapsed_label(start_ms / 1000),
                            start_ms: Some(start_ms),
                            end_ms: Some(self.since_start(turn.ended)),
                            src: turn.original.clone(),
                            tgt: turn.translation.clone(),
                            route_id: turn.route_id.clone(),
                            engine: turn.engine.clone(),
                            source_lang: turn.source_language.clone(),
                            target_lang: turn.target_language.clone(),
                        }
                    })
                    .collect(),
            }],
        }
    }
}

fn unique_engines(routes: &[SessionRoute]) -> String {
    let mut engines = Vec::new();
    for route in routes {
        if !engines.contains(&route.engine) {
            engines.push(route.engine.clone());
        }
    }
    engines.join("+")
}

#[cfg(test)]
mod tests {
    use super::super::provider::FragmentKind;
    use super::super::transcript::TurnAssembler;
    use super::super::SYSTEM_ROUTE;
    use super::*;
    use chrono::TimeDelta;

    /// A turn heard from `began` to `ended`, in milliseconds after the journal's start.
    fn turn(journal: &Journal, began: i64, ended: i64) -> TranscriptTurn {
        let config = AppConfig::default();
        let mut turns = TurnAssembler::new(SYSTEM_ROUTE, &config.routes.system);
        turns.push(FragmentKind::Original, "one".into(), true);
        let (mut outputs, _) = turns.push(FragmentKind::Translation, "一".into(), true);
        let mut turn = outputs.remove(0);
        turn.began = journal.started_at + TimeDelta::milliseconds(began);
        turn.ended = journal.started_at + TimeDelta::milliseconds(ended);
        turn
    }

    #[test]
    fn a_turn_is_stamped_from_the_start_by_the_wall_clock() {
        let mut journal = Journal::new(&AppConfig::default());
        journal.add(turn(&journal, 61_250, 64_900));

        let data = journal.data();
        let segment = &data.chunks[0].segments[0];
        assert_eq!(segment.ts, "00:01:01");
        assert_eq!(
            (segment.start_ms, segment.end_ms),
            (Some(61_250), Some(64_900))
        );
        assert_eq!(data.duration_sec, 64);
    }

    #[test]
    fn the_total_covers_a_turn_that_arrived_after_the_stop() {
        let mut journal = Journal::new(&AppConfig::default());
        journal.finish();
        assert_eq!(journal.data().duration_sec, 0);

        journal.add(turn(&journal, 70_000, 75_000));
        assert_eq!(journal.data().duration_sec, 75);
    }
}
