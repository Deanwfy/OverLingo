//! Subtitles from a recogniser and a translator that know nothing of each other: where a
//! segment ends, and when text that is still changing is worth translating. No I/O and no
//! clock: time is counted in the audio that has passed, so each rule can be scripted.

use super::FragmentKind;
use crate::audio::TARGET_SAMPLE_RATE;
use std::collections::VecDeque;

/// Whether a recogniser may be told to finalise what it has heard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cuts {
    /// It finalises by itself, or a forced final garbles what follows.
    Never,
    /// A forced final is clean when it lands in a pause.
    Pauses,
}

/// What the cascade wants done.
#[derive(Debug, PartialEq)]
pub enum Out {
    /// Tell the recogniser to finalise what it has heard.
    Cut,
    Translate {
        id: u64,
        text: String,
    },
    Fragment {
        kind: FragmentKind,
        text: String,
        final_fragment: bool,
    },
}

const FRAME_MS: u64 = 20;
const FRAME_SAMPLES: usize = (TARGET_SAMPLE_RATE as u64 * FRAME_MS / 1000) as usize;

/// Speech left without a final for this long is cut at the next pause.
const PATIENCE_MS: u64 = 5_000;
const PAUSE_MS: u64 = 400;
/// Past this a shorter pause will do.
const CAP_MS: u64 = 12_000;
const SHORT_PAUSE_MS: u64 = 120;
/// Text that no pause has let out for this long, over music mostly: one split word beats
/// a segment with no end.
const LAST_RESORT_MS: u64 = 30_000;

/// Changing text is translated once it has stood this long, and no more often than the
/// interval.
const SETTLE_MS: u64 = 120;
const PARTIAL_INTERVAL_MS: u64 = 500;

/// Tells speech from the room it is spoken in, by level over a floor: the quietest frame
/// of the last few seconds, which the gaps between words keep at the room's own level.
struct Levels {
    recent: VecDeque<f64>,
    loud_run: u32,
    speaking: bool,
}

impl Levels {
    const SILENCE_DB: f64 = -90.0;
    const FLOOR_FRAMES: usize = (3_000 / FRAME_MS) as usize;
    /// How far over the floor counts as speech, and the least it has to reach.
    const MARGIN_DB: f64 = 12.0;
    const QUIETEST_SPEECH_DB: f64 = -50.0;
    /// A click is not speech: it takes this many loud frames in a row to end a pause.
    const ONSET_FRAMES: u32 = 2;

    fn new() -> Self {
        Self {
            recent: VecDeque::with_capacity(Self::FLOOR_FRAMES),
            loud_run: 0,
            speaking: false,
        }
    }

    fn feed(&mut self, frame: &[i16]) -> bool {
        let power = frame
            .iter()
            .map(|sample| {
                let value = f64::from(*sample) / 32768.0;
                value * value
            })
            .sum::<f64>()
            / frame.len() as f64;
        let level = if power > 0.0 {
            (10.0 * power.log10()).max(Self::SILENCE_DB)
        } else {
            Self::SILENCE_DB
        };
        if self.recent.len() == Self::FLOOR_FRAMES {
            self.recent.pop_front();
        }
        self.recent.push_back(level);
        let floor = self.recent.iter().copied().fold(f64::INFINITY, f64::min);
        let loud = level > (floor + Self::MARGIN_DB).max(Self::QUIETEST_SPEECH_DB);
        self.loud_run = if loud { self.loud_run + 1 } else { 0 };
        self.speaking = loud && (self.speaking || self.loud_run >= Self::ONSET_FRAMES);
        self.speaking
    }
}

/// Decides when to ask for a final. Every cut but the last resort lands in a pause that is
/// happening now: the recogniser finalises all it has heard, so a cut anywhere else splits
/// a word.
#[derive(Default)]
struct Segmenter {
    /// When what still waits for a final began: the speech as heard, or its text if that
    /// came first, as it does over sound the levels cannot tell from speech.
    waiting_since: Option<u64>,
    quiet_since: Option<u64>,
}

impl Segmenter {
    fn feed(&mut self, speaking: bool, now: u64) -> bool {
        if speaking {
            self.quiet_since = None;
            self.waiting_since.get_or_insert(now);
        } else {
            self.quiet_since.get_or_insert(now);
        }
        let Some(since) = self.waiting_since else {
            return false;
        };
        let paused = self.quiet_since.is_some_and(|quiet_since| {
            let waited = quiet_since.saturating_sub(since);
            let pause = if waited >= CAP_MS {
                SHORT_PAUSE_MS
            } else {
                PAUSE_MS
            };
            waited >= PATIENCE_MS && now - quiet_since >= pause
        });
        if !paused && now - since < LAST_RESORT_MS {
            return false;
        }
        self.waiting_since = None;
        true
    }

    /// A final arrived: what waits now is only what is being said this moment.
    fn finalised(&mut self, now: u64) {
        self.waiting_since = self.quiet_since.is_none().then_some(now);
    }
}

enum Request {
    Final,
    /// `stale` once its segment was finalised under it.
    Partial {
        stale: bool,
    },
}

pub struct Cascade {
    cuts: Cuts,
    levels: Levels,
    segmenter: Segmenter,
    /// Samples that did not fill a frame yet.
    rest: Vec<i16>,
    now: u64,
    finals: VecDeque<String>,
    /// The changing text, and when it last changed.
    partial: Option<(String, u64)>,
    in_flight: Option<(u64, Request)>,
    last_partial: Option<(String, u64)>,
    next_id: u64,
}

impl Cascade {
    pub fn new(cuts: Cuts) -> Self {
        Self {
            cuts,
            levels: Levels::new(),
            segmenter: Segmenter::default(),
            rest: Vec::new(),
            now: 0,
            finals: VecDeque::new(),
            partial: None,
            in_flight: None,
            last_partial: None,
            next_id: 0,
        }
    }

    /// 16 kHz mono s16le, any length.
    pub fn audio(&mut self, pcm: &[u8]) -> Vec<Out> {
        let mut out = Vec::new();
        self.rest.extend(
            pcm.as_chunks::<2>()
                .0
                .iter()
                .map(|pair| i16::from_le_bytes(*pair)),
        );
        let (frames, _) = self.rest.as_chunks::<FRAME_SAMPLES>();
        let whole = frames.len() * FRAME_SAMPLES;
        for frame in frames {
            self.now += FRAME_MS;
            let speaking = self.levels.feed(frame);
            if self.segmenter.feed(speaking, self.now) && self.cuts == Cuts::Pauses {
                out.push(Out::Cut);
            }
        }
        self.rest.drain(..whole);
        self.pump(&mut out);
        out
    }

    /// Recognised text: the whole segment so far.
    pub fn text(&mut self, text: &str, final_fragment: bool) -> Vec<Out> {
        let mut out = Vec::new();
        let text = text.trim();
        if final_fragment {
            self.segmenter.finalised(self.now);
            self.partial = None;
            self.last_partial = None;
            if let Some((_, Request::Partial { stale })) = &mut self.in_flight {
                *stale = true;
            }
        } else if !text.is_empty() {
            self.segmenter.waiting_since.get_or_insert(self.now);
        }
        if text.is_empty() {
            return out;
        }
        out.push(Out::Fragment {
            kind: FragmentKind::Original,
            text: text.to_owned(),
            final_fragment,
        });
        if final_fragment {
            self.finals.push_back(text.to_owned());
        } else if self.partial.as_ref().is_none_or(|(held, _)| held != text) {
            self.partial = Some((text.to_owned(), self.now));
        }
        self.pump(&mut out);
        out
    }

    /// The answer to a `Translate`; `None` when it failed.
    pub fn translation(&mut self, id: u64, text: Option<&str>) -> Vec<Out> {
        let mut out = Vec::new();
        if self.in_flight.as_ref().is_none_or(|(sent, _)| *sent != id) {
            return out;
        }
        let (_, request) = self.in_flight.take().expect("checked above");
        let keep = !matches!(request, Request::Partial { stale: true });
        if let Some(text) = text.map(str::trim).filter(|text| keep && !text.is_empty()) {
            out.push(Out::Fragment {
                kind: FragmentKind::Translation,
                text: text.to_owned(),
                final_fragment: matches!(request, Request::Final),
            });
        }
        self.pump(&mut out);
        out
    }

    /// Whether every final has its translation, so a stopped session may close.
    pub fn settled(&self) -> bool {
        self.finals.is_empty() && !matches!(self.in_flight, Some((_, Request::Final)))
    }

    /// One request out at a time, finals first: a segment's translation is never overtaken
    /// by the next segment's.
    fn pump(&mut self, out: &mut Vec<Out>) {
        if self.in_flight.is_some() {
            return;
        }
        let (text, request) = if let Some(text) = self.finals.pop_front() {
            (text, Request::Final)
        } else {
            let Some((text, changed)) = &self.partial else {
                return;
            };
            let settled = self.now - changed >= SETTLE_MS;
            let due = self
                .last_partial
                .as_ref()
                .is_none_or(|(sent, at)| sent != text && self.now - at >= PARTIAL_INTERVAL_MS);
            if !(settled && due) {
                return;
            }
            self.last_partial = Some((text.clone(), self.now));
            (text.clone(), Request::Partial { stale: false })
        };
        self.next_id += 1;
        self.in_flight = Some((self.next_id, request));
        out.push(Out::Translate {
            id: self.next_id,
            text,
        });
    }
}

/// A square wave: its level is its amplitude, which keeps a test's arithmetic plain.
#[cfg(test)]
pub(super) fn sound(ms: u64, amplitude: i16) -> Vec<u8> {
    (0..ms * u64::from(TARGET_SAMPLE_RATE) / 1000)
        .flat_map(|index| {
            (if index % 2 == 0 {
                amplitude
            } else {
                -amplitude
            })
            .to_le_bytes()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEECH: i16 = 6000;
    /// Six seconds of speech end in a syllable gap, which already counts towards the pause.
    const LAST_SYLLABLE: u64 = 6_000 - FRAME_MS;

    /// Feeds each `(milliseconds, amplitude)` stretch and returns when cuts were asked for.
    /// Speech comes as syllables with a short gap, and shows up as text when it starts.
    fn cuts_at(cascade: &mut Cascade, script: &[(u64, i16)]) -> Vec<u64> {
        let mut cuts = Vec::new();
        for (ms, amplitude) in script {
            if *amplitude == SPEECH {
                cascade.text("words", false);
            }
            for frame in 0..ms / FRAME_MS {
                let gap = *amplitude == SPEECH && frame % 10 >= 8;
                let level = if gap { 0 } else { *amplitude };
                if cascade.audio(&sound(FRAME_MS, level)).contains(&Out::Cut) {
                    cuts.push(cascade.now);
                }
            }
        }
        cuts
    }

    fn fragment(kind: FragmentKind, text: &str, final_fragment: bool) -> Out {
        Out::Fragment {
            kind,
            text: text.into(),
            final_fragment,
        }
    }

    fn translate(id: u64, text: &str) -> Out {
        Out::Translate {
            id,
            text: text.into(),
        }
    }

    #[test]
    fn a_cut_lands_in_the_pause_after_enough_speech() {
        let mut cascade = Cascade::new(Cuts::Pauses);
        assert_eq!(
            cuts_at(
                &mut cascade,
                &[(6_000, SPEECH), (1_000, 0), (2_000, SPEECH)]
            ),
            [LAST_SYLLABLE + PAUSE_MS]
        );
    }

    #[test]
    fn a_recogniser_that_must_not_be_cut_never_is() {
        let mut cascade = Cascade::new(Cuts::Never);
        assert!(cuts_at(&mut cascade, &[(40_000, SPEECH), (1_000, 0)]).is_empty());
        assert!(cuts_at(&mut cascade, &[(40_000, 300)]).is_empty());
    }

    #[test]
    fn a_short_stretch_of_speech_is_left_whole() {
        let mut cascade = Cascade::new(Cuts::Pauses);
        assert!(cuts_at(
            &mut cascade,
            &[(3_000, SPEECH), (1_000, 0), (1_000, SPEECH)]
        )
        .is_empty());
    }

    #[test]
    fn a_long_wait_settles_for_a_short_pause() {
        let script = |gap_at: u64| [(gap_at, SPEECH), (200, 0), (14_000 - gap_at, SPEECH)];
        let mut early = Cascade::new(Cuts::Pauses);
        assert!(cuts_at(&mut early, &script(8_000)).is_empty());
        let mut late = Cascade::new(Cuts::Pauses);
        assert_eq!(
            cuts_at(&mut late, &script(12_500)),
            [12_500 + SHORT_PAUSE_MS + FRAME_MS]
        );
    }

    #[test]
    fn the_recognisers_own_final_restarts_the_wait() {
        let mut cascade = Cascade::new(Cuts::Pauses);
        assert!(cuts_at(&mut cascade, &[(4_000, SPEECH)]).is_empty());
        cascade.text("a sentence", true);
        assert!(cuts_at(&mut cascade, &[(3_000, SPEECH), (1_000, 0)]).is_empty());
    }

    #[test]
    fn sound_that_never_pauses_is_cut_in_the_end() {
        let mut cascade = Cascade::new(Cuts::Pauses);
        cascade.text("words", false);
        let cuts = (0..40_000 / FRAME_MS)
            .filter(|_| cascade.audio(&sound(FRAME_MS, SPEECH)).contains(&Out::Cut))
            .count();
        assert_eq!((cuts, cascade.now), (1, 40_000));
    }

    #[test]
    fn a_steady_hum_is_not_speech() {
        let mut cascade = Cascade::new(Cuts::Pauses);
        let hum = 300;
        let mut cuts = Vec::new();
        for (ms, speech) in [(2_000, false), (6_000, true), (1_000, false), (3_000, true)] {
            if speech {
                cascade.text("words", false);
            }
            for frame in 0..ms / FRAME_MS {
                let level = if speech && frame % 10 < 8 {
                    SPEECH
                } else {
                    hum
                };
                if cascade.audio(&sound(FRAME_MS, level)).contains(&Out::Cut) {
                    cuts.push(cascade.now);
                }
            }
        }
        assert_eq!(cuts, [2_000 + LAST_SYLLABLE + PAUSE_MS]);
    }

    #[test]
    fn a_click_does_not_end_a_pause() {
        let mut cascade = Cascade::new(Cuts::Pauses);
        let cuts = cuts_at(
            &mut cascade,
            &[(6_000, SPEECH), (200, 0), (FRAME_MS, SPEECH), (400, 0)],
        );
        assert_eq!(cuts, [LAST_SYLLABLE + PAUSE_MS]);
    }

    #[test]
    fn a_final_is_translated_at_once() {
        let mut cascade = Cascade::new(Cuts::Never);
        assert_eq!(
            cascade.text(" Hello. ", true),
            [
                fragment(FragmentKind::Original, "Hello.", true),
                translate(1, "Hello.")
            ]
        );
        assert!(!cascade.settled());
        assert_eq!(
            cascade.translation(1, Some("你好。")),
            [fragment(FragmentKind::Translation, "你好。", true)]
        );
        assert!(cascade.settled());
    }

    #[test]
    fn finals_are_translated_one_at_a_time_in_order() {
        let mut cascade = Cascade::new(Cuts::Never);
        cascade.text("One.", true);
        assert_eq!(
            cascade.text("Two.", true),
            [fragment(FragmentKind::Original, "Two.", true)]
        );
        assert_eq!(
            cascade.translation(1, Some("一。")),
            [
                fragment(FragmentKind::Translation, "一。", true),
                translate(2, "Two.")
            ]
        );
    }

    #[test]
    fn changing_text_is_translated_once_it_has_stood_and_not_too_often() {
        let mut cascade = Cascade::new(Cuts::Never);
        assert_eq!(
            cascade.text("Hel", false),
            [fragment(FragmentKind::Original, "Hel", false)]
        );
        assert!(cascade.audio(&sound(SETTLE_MS - FRAME_MS, 0)).is_empty());
        assert_eq!(cascade.audio(&sound(FRAME_MS, 0)), [translate(1, "Hel")]);
        assert_eq!(
            cascade.translation(1, Some("你")),
            [fragment(FragmentKind::Translation, "你", false)]
        );
        cascade.text("Hello there", false);
        assert!(cascade
            .audio(&sound(PARTIAL_INTERVAL_MS - FRAME_MS, 0))
            .is_empty());
        assert_eq!(
            cascade.audio(&sound(FRAME_MS, 0)),
            [translate(2, "Hello there")]
        );
    }

    #[test]
    fn text_that_did_not_change_is_not_translated_again() {
        let mut cascade = Cascade::new(Cuts::Never);
        cascade.text("Hello", false);
        cascade.audio(&sound(SETTLE_MS, 0));
        cascade.translation(1, Some("你好"));
        cascade.text("Hello", false);
        assert!(cascade.audio(&sound(2_000, 0)).is_empty());
    }

    #[test]
    fn an_answer_for_text_since_finalised_is_dropped() {
        let mut cascade = Cascade::new(Cuts::Never);
        cascade.text("Hello the", false);
        cascade.audio(&sound(SETTLE_MS, 0));
        assert_eq!(
            cascade.text("Hello there.", true),
            [fragment(FragmentKind::Original, "Hello there.", true)]
        );
        assert_eq!(
            cascade.translation(1, Some("你好那个")),
            [translate(2, "Hello there.")]
        );
        assert_eq!(
            cascade.translation(2, Some("你好。")),
            [fragment(FragmentKind::Translation, "你好。", true)]
        );
    }

    #[test]
    fn an_empty_final_says_nothing() {
        let mut cascade = Cascade::new(Cuts::Never);
        assert!(cascade.text("  ", true).is_empty());
        assert!(cascade.settled());
    }

    #[test]
    fn a_failed_translation_does_not_hold_up_the_next() {
        let mut cascade = Cascade::new(Cuts::Never);
        cascade.text("One.", true);
        cascade.text("Two.", true);
        assert_eq!(cascade.translation(1, None), [translate(2, "Two.")]);
    }

    /// A recorded session replayed against a translator that takes `latency` to answer:
    /// whatever the timing, each final gets its translation, in order, and no partial
    /// translation follows the final of its own segment.
    fn replay(recording: &str, cuts: Cuts, latency: u64) {
        let mut cascade = Cascade::new(cuts);
        let mut answers: VecDeque<(u64, u64, String)> = VecDeque::new();
        let mut finals = Vec::new();
        let mut translated = Vec::new();
        let mut open_segment = false;
        let mut handle = |outs: Vec<Out>, now: u64, answers: &mut VecDeque<(u64, u64, String)>| {
            for out in outs {
                match out {
                    Out::Translate { id, text } => answers.push_back((now + latency, id, text)),
                    Out::Fragment {
                        kind: FragmentKind::Original,
                        text,
                        final_fragment,
                    } => {
                        open_segment = !final_fragment;
                        if final_fragment {
                            finals.push(text);
                        }
                    }
                    Out::Fragment {
                        kind: FragmentKind::Translation,
                        text,
                        final_fragment,
                    } => {
                        if final_fragment {
                            translated.push(text);
                        } else {
                            assert!(open_segment, "partial translation after its final: {text}");
                            assert_eq!(translated.len(), finals.len(), "partial before a final");
                        }
                    }
                    Out::Cut => {}
                }
            }
        };
        let mut events = recording.lines().map(|line| {
            let mut fields = line.splitn(3, '\t');
            let at: u64 = fields.next().unwrap().parse().unwrap();
            (at, fields.next().unwrap() == "F", fields.next().unwrap())
        });
        let mut next = events.next();
        loop {
            let now = cascade.now;
            while answers.front().is_some_and(|(due, ..)| *due <= now) {
                let (_, id, text) = answers.pop_front().unwrap();
                let outs = cascade.translation(id, Some(&format!("<{text}>")));
                handle(outs, now, &mut answers);
            }
            while let Some((_, final_fragment, text)) = next.filter(|(at, ..)| *at <= now) {
                let outs = cascade.text(text, final_fragment);
                handle(outs, now, &mut answers);
                next = events.next();
            }
            if next.is_none() && answers.is_empty() {
                break;
            }
            let outs = cascade.audio(&sound(FRAME_MS, SPEECH));
            handle(outs, cascade.now, &mut answers);
        }
        assert!(cascade.settled());
        assert!(finals.len() > 3);
        assert_eq!(
            translated,
            finals
                .iter()
                .map(|text| format!("<{text}>"))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_recorded_session_keeps_its_translations_in_step() {
        let english = include_str!("../../../tests/fixtures/cascade/speech-en.tsv");
        let chinese = include_str!("../../../tests/fixtures/cascade/speech-zh.tsv");
        for latency in [0, 40, 700, 2_500] {
            replay(english, Cuts::Never, latency);
            replay(chinese, Cuts::Pauses, latency);
        }
    }
}
