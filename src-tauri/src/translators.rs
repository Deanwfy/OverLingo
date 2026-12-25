use crate::app_config::{AppConfig, RouteConfig};
use crate::credentials::CredentialStore;
use crate::providers::openai_realtime::{self, OpenAiRealtimeConfig};
use crate::providers::process::{self, ProcessConfig, Status};
use crate::providers::qwen_realtime::{self, QwenRealtimeConfig};
use crate::providers::soniox_realtime::{self, SonioxRealtimeConfig};
use crate::providers::{apple, Events, Failure, Probe, ProviderState};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::LazyLock;

mod assets;

pub(crate) use assets::{
    asset_engines, asset_status, download_translation, install_asset, release_asset, route_needs,
    translation_offered,
};

/// Everything one route needs to dial its translator. `api_key` is resolved from the
/// store by engine id, so no provider names itself twice.
struct StartRequest<'a> {
    config: &'a AppConfig,
    route: &'a RouteConfig,
    api_key: &'a str,
    /// The catalog's protocol tag for the route's model; only the provider reads it.
    protocol: Option<&'a str>,
}

/// A provider: contributes one or more models, under one API key if it takes one.
/// Everything provider-specific lives in this table so the layers above stay engine-blind.
struct Engine {
    id: &'static str,
    /// The provider-owned settings that force a session rebuild when they change.
    fingerprint: fn(&AppConfig) -> String,
    /// Whether what it needs beyond an API key is in place.
    set_up: fn(&AppConfig, &Machine) -> bool,
    open: fn(StartRequest, Events, &ProviderState) -> Result<u64, Failure>,
    /// Whether this provider can drive a model tagged with the given catalog protocol.
    speaks: fn(Option<&str>) -> bool,
    /// How to test its key, dialling the given model.
    probe: fn(&AppConfig, &str) -> Result<Probe, String>,
    /// Set for an engine that runs as a process of its own and installs its assets.
    process: Option<Process>,
}

struct Process {
    /// Its executable, where this machine can run it.
    binary: fn() -> Option<PathBuf>,
}

/// Regions the LiveTranslate realtime endpoint is documented in. Model Studio runs in more
/// of them, but each region carries its own model catalog, so availability is per model.
const QWEN_REGIONS: &[(&str, &str)] = &[("beijing", "cn-beijing"), ("singapore", "ap-southeast-1")];

/// The Alibaba Cloud region id behind a stored region name.
pub(crate) fn qwen_region(name: &str) -> Option<&'static str> {
    QWEN_REGIONS
        .iter()
        .find(|(stored, _)| *stored == name)
        .map(|(_, region)| *region)
}

const ENGINES: &[Engine] = &[
    Engine {
        id: "apple",
        fingerprint: |_| String::new(),
        set_up: |_, machine| machine.status("apple").is_some_and(assets::usable),
        open: |request, events, state| {
            let config = ProcessConfig {
                binary: assets::process_binary("apple")?,
                source_language: request.route.source_language.clone(),
                target_language: request.route.target_language.clone(),
            };
            Ok(process::start_session("apple", config, events, state))
        },
        speaks: |protocol| protocol.is_none(),
        probe: |_, _| Err("the on-device engine has no key to test".into()),
        process: Some(Process {
            binary: apple::binary,
        }),
    },
    Engine {
        id: "qwen",
        fingerprint: |config| {
            format!(
                "{}\u{1f}{}",
                config.qwen.region.as_str(),
                config.qwen.workspace_id.as_str()
            )
        },
        set_up: |config, _| !config.qwen.workspace_id.trim().is_empty(),
        open: |request, events, state| {
            qwen_realtime::start_session(
                QwenRealtimeConfig {
                    api_key: request.api_key.to_owned(),
                    source_language: request.route.source_language.clone(),
                    target_language: request.route.target_language.clone(),
                    region: request.config.qwen.region.clone(),
                    workspace_id: request.config.qwen.workspace_id.clone(),
                    model: request.route.model.clone(),
                    protocol: qwen_realtime::Protocol::parse(request.protocol)?,
                },
                events,
                state,
            )
            .map_err(Failure::from)
        },
        speaks: |protocol| qwen_realtime::Protocol::parse(protocol).is_ok(),
        probe: |config, model| {
            qwen_realtime::probe(&config.qwen.region, &config.qwen.workspace_id, model)
        },
        process: None,
    },
    Engine {
        id: "soniox",
        fingerprint: |_| String::new(),
        set_up: |_, _| true,
        open: |request, events, state| {
            soniox_realtime::start_session(
                SonioxRealtimeConfig {
                    api_key: request.api_key.to_owned(),
                    model: request.route.model.clone(),
                    source_language: request.route.source_language.clone(),
                    target_language: request.route.target_language.clone(),
                },
                events,
                state,
            )
            .map_err(Failure::from)
        },
        speaks: |protocol| protocol.is_none(),
        probe: |_, model| Ok(soniox_realtime::probe(model)),
        process: None,
    },
    Engine {
        id: "openai",
        fingerprint: |_| String::new(),
        set_up: |_, _| true,
        open: |request, events, state| {
            openai_realtime::start_session(
                OpenAiRealtimeConfig {
                    api_key: request.api_key.to_owned(),
                    model: request.route.model.clone(),
                    target_language: request.route.target_language.clone(),
                },
                events,
                state,
            )
            .map_err(Failure::from)
        },
        speaks: |protocol| protocol.is_none(),
        probe: |_, model| Ok(openai_realtime::probe(model)),
        process: None,
    },
];

/// A single translator model. `engine` names the provider that owns its API key; a provider
/// with several models contributes several entries, so nothing downstream unpacks a nested list.
#[derive(Deserialize)]
struct Translator {
    id: String,
    #[serde(rename = "provider")]
    engine: String,
    /// Which wire protocol the provider speaks for this model, when it has more than one.
    protocol: Option<String>,
    /// The model a retired route on this provider falls back to; one per provider.
    #[serde(default)]
    default: bool,
    languages: Languages,
}

/// Language codes are BCP 47 throughout; an adapter translates its provider's spellings.
#[derive(Deserialize)]
struct Languages {
    /// `None` when the model has no restriction of its own on this end.
    source: Option<Codes>,
    target: Option<Codes>,
    /// Target → the sources allowed into it, for providers that only pair some languages.
    #[serde(default)]
    pairs: HashMap<String, Vec<String>>,
}

/// A list as the catalog writes it: inline, or the name of a set several models share.
#[derive(Deserialize)]
#[serde(untagged)]
enum Codes {
    Inline(Vec<String>),
    Set(String),
}

impl Codes {
    fn resolve(&mut self, sets: &HashMap<String, Vec<String>>) {
        if let Codes::Set(name) = self {
            let codes = sets
                .get(name)
                .unwrap_or_else(|| panic!("unknown language set {name}"));
            *self = Codes::Inline(codes.clone());
        }
    }

    fn contains(&self, code: &str) -> bool {
        match self {
            Codes::Inline(codes) => codes.iter().any(|known| known == code),
            Codes::Set(name) => unreachable!("language set {name} is resolved at load"),
        }
    }
}

impl Languages {
    fn allows(&self, source: &str, target: &str) -> bool {
        let within =
            |codes: Option<&Codes>, code: &str| codes.is_none_or(|codes| codes.contains(code));
        let paired = |sources: &Vec<String>| sources.iter().any(|known| known == source);
        within(self.source.as_ref(), source)
            && within(self.target.as_ref(), target)
            && self.pairs.get(target).is_none_or(paired)
    }

    fn resolve(&mut self, sets: &HashMap<String, Vec<String>>) {
        for codes in [&mut self.source, &mut self.target].into_iter().flatten() {
            codes.resolve(sets);
        }
    }
}

/// What an engine is, where the interface needs to know it too.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Facts {
    id: String,
    key: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Catalog {
    engines: Vec<Facts>,
    language_sets: HashMap<String, Vec<String>>,
    models: Vec<Translator>,
}

/// The model catalog, read from the same file as the interface so the two cannot drift.
/// - GPT Realtime Translate translates into 13 languages but recognises the 70+ listed in
///   OpenAI's realtime translation guide, by English name only. Mapped by judgement:
///   "Norwegian" is `nb` beside "Nynorsk" as `nn`; "Filipino" and "Tagalog" are one
///   language, kept once as `fil`.
/// - Soniox's lists are what `GET /v1/models` returns for the model, with its `no` and `tl`
///   written as `nb` and `fil`.
/// - Both Qwen models share Alibaba's one table of 60; 3.8 detects the source itself but
///   recognises the same set.
/// - Apple's list is the languages the system both recognises and translates either way,
///   as it reported on macOS 27.2. What a machine has installed is asked of the engine,
///   not written here.
static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    let mut catalog: Catalog =
        serde_json::from_str(include_str!("../../src/core/translators.json"))
            .expect("src/core/translators.json is a valid catalog");
    for entry in &mut catalog.models {
        entry.languages.resolve(&catalog.language_sets);
    }
    catalog
});

fn translator(model: &str) -> Option<&'static Translator> {
    CATALOG.models.iter().find(|entry| entry.id == model)
}

fn engine(id: &str) -> Option<&'static Engine> {
    ENGINES.iter().find(|entry| entry.id == id)
}

fn facts(id: &str) -> Option<&'static Facts> {
    CATALOG.engines.iter().find(|entry| entry.id == id)
}

/// Whether an engine is reached with an API key.
pub(crate) fn takes_key(id: &str) -> bool {
    facts(id).is_some_and(|entry| entry.key)
}

pub(crate) fn engine_of(model: &str) -> Option<&'static str> {
    translator(model).map(|entry| entry.engine.as_str())
}

/// The providers that take a key, in declaration order; the credential store enumerates
/// from here rather than keeping its own list.
pub(crate) fn keyed_engine_ids() -> impl Iterator<Item = &'static str> {
    ENGINES
        .iter()
        .map(|entry| entry.id)
        .filter(|id| takes_key(id))
}

/// What this machine holds beyond its settings: the stored keys, and what the engines that
/// install assets last said they have (`None` until one has answered).
pub(crate) struct Machine<'a> {
    pub(crate) credentials: &'a CredentialStore,
    pub(crate) assets: &'a HashMap<String, Option<Status>>,
}

impl Machine<'_> {
    fn status(&self, id: &str) -> Option<&Status> {
        self.assets.get(id)?.as_ref()
    }
}

/// Which engines are set up: a key alone is not enough for one that needs more, and one
/// that installs its assets needs enough of them to start anything. What a route's
/// languages still lack is the route's matter (`route_needs`).
/// Serializes as `{"qwen": true, …}`; the picker offers only the ready ones.
pub(crate) fn ready_engines(config: &AppConfig, machine: &Machine) -> HashMap<String, bool> {
    ENGINES
        .iter()
        .map(|entry| (entry.id.to_owned(), is_ready(entry, config, machine)))
        .collect()
}

fn is_ready(entry: &Engine, config: &AppConfig, machine: &Machine) -> bool {
    let keyed = !takes_key(entry.id) || machine.credentials.has(entry.id);
    keyed && (entry.set_up)(config, machine)
}

/// Two routes whose fingerprints match can keep their websockets across a settings change.
pub(crate) fn settings_fingerprint(id: &str, config: &AppConfig) -> String {
    engine(id).map_or_else(String::new, |entry| (entry.fingerprint)(config))
}

/// Why a route cannot start.
#[derive(Debug, PartialEq)]
pub(crate) enum Blocker {
    /// Its own settings, as the code the start is refused with: which translator it uses,
    /// or its languages.
    Route(&'static str),
    /// No translator is set up, so the route has none to choose.
    NoTranslator,
    /// Its languages are not all installed: see [`route_needs`].
    Assets,
}

/// What keeps a route from starting, if anything.
pub(crate) fn route_blocker(
    route: &RouteConfig,
    config: &AppConfig,
    machine: &Machine,
) -> Option<Blocker> {
    // A translator that cannot start reads as none, here as in the picker.
    let chosen = engine_of(&route.model).and_then(engine);
    if chosen.is_some_and(|entry| is_ready(entry, config, machine)) {
        if let Some(code) = route_config_error(route) {
            return Some(Blocker::Route(code));
        }
        let missing = !route_needs(route, machine.assets).is_empty();
        return missing.then_some(Blocker::Assets);
    }
    let any_ready = ENGINES.iter().any(|entry| is_ready(entry, config, machine));
    Some(if any_ready {
        Blocker::Route("chooseTranslator")
    } else {
        Blocker::NoTranslator
    })
}

/// Why a route cannot run as configured, if anything. The picker deliberately lets the user
/// pass through invalid combinations — otherwise some valid destinations are unreachable,
/// since only one field can change at a time — so the check lives here instead.
pub(crate) fn route_config_error(route: &RouteConfig) -> Option<&'static str> {
    let (source, target) = (&route.source_language, &route.target_language);
    let Some(entry) = translator(&route.model) else {
        return Some("noTranslator");
    };
    if source == target {
        return Some("invalidLanguagePair");
    }
    if !entry.languages.allows(source, target) {
        return Some("unsupportedLanguage");
    }
    None
}

pub(crate) fn open_session(
    config: &AppConfig,
    route: &RouteConfig,
    credentials: &CredentialStore,
    events: Events,
    state: &ProviderState,
) -> Result<u64, Failure> {
    let Some(entry) = engine(&route.engine) else {
        return Err(format!("Unsupported translator: {}", route.engine).into());
    };
    let protocol = translator(&route.model).and_then(|model| model.protocol.as_deref());
    if !(entry.speaks)(protocol) {
        return Err(format!("Unsupported protocol for {}", route.model).into());
    }
    let request = StartRequest {
        config,
        route,
        api_key: credentials.get(&route.engine),
        protocol,
    };
    (entry.open)(request, events, state)
}

/// How to test a provider's key. Dials its default model: a key is the provider's, not a
/// model's.
pub(crate) fn probe(id: &str, config: &AppConfig) -> Result<Probe, String> {
    let entry = engine(id).ok_or_else(|| format!("Unsupported translator: {id}"))?;
    (entry.probe)(config, default_model(id))
}

/// The model a route falls back to when its stored one has been retired.
pub(crate) fn default_model(engine: &str) -> &'static str {
    CATALOG
        .models
        .iter()
        .find(|entry| entry.engine == engine && entry.default)
        .map_or("", |entry| entry.id.as_str())
}

#[cfg(test)]
pub(crate) fn model_ids() -> impl Iterator<Item = &'static str> {
    CATALOG.models.iter().map(|entry| entry.id.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::process::Asset;

    #[test]
    fn model_ids_are_unique_and_dispatchable() {
        for entry in CATALOG.models.iter() {
            assert!(engine(&entry.engine).is_some(), "{}", entry.id);
            // A duplicate id would resolve to the earlier entry instead of this one.
            assert_eq!(engine_of(&entry.id), Some(entry.engine.as_str()));
        }
    }

    /// An engine with no default would leave a retired route with nothing to dial, and two
    /// would make the fallback depend on file order.
    #[test]
    fn every_engine_has_exactly_one_default() {
        for engine in ENGINES {
            let defaults = CATALOG
                .models
                .iter()
                .filter(|entry| entry.engine == engine.id && entry.default)
                .count();
            assert_eq!(defaults, 1, "{}", engine.id);
        }
    }

    /// A model whose protocol its provider cannot speak would fail only when dialled.
    #[test]
    fn every_model_names_a_protocol_its_engine_speaks() {
        for entry in CATALOG.models.iter() {
            let engine = engine(&entry.engine).unwrap();
            assert!((engine.speaks)(entry.protocol.as_deref()), "{}", entry.id);
        }
    }

    /// Distinct settings must not collide into one fingerprint, or a route would keep a
    /// websocket opened with the wrong workspace.
    #[test]
    fn fingerprint_separates_adjacent_fields() {
        let with = |region: &str, workspace: &str| {
            let mut config = AppConfig::default();
            config.qwen.region = region.into();
            config.qwen.workspace_id = workspace.into();
            settings_fingerprint("qwen", &config)
        };
        assert_ne!(with("beijing", "ws"), with("beijingws", ""));
    }

    /// The engine table and the catalog's engine facts describe the same engines.
    #[test]
    fn every_engine_has_its_facts_in_the_catalog() {
        let listed = CATALOG.engines.iter().map(|entry| entry.id.as_str());
        let mut listed = listed.collect::<Vec<_>>();
        let mut built = ENGINES.iter().map(|entry| entry.id).collect::<Vec<_>>();
        listed.sort_unstable();
        built.sort_unstable();
        assert_eq!(listed, built);
    }

    type Assets = HashMap<String, Option<Status>>;

    /// What the on-device engine says of a machine with these recognition languages and
    /// translation pairs installed.
    fn apple_with(recognition: &[&str], pairs: &[(&str, &str)]) -> Assets {
        let status = Status {
            available: true,
            recognition: recognition
                .iter()
                .map(|code| ((*code).to_owned(), Asset::Installed))
                .collect(),
            translation: pairs
                .iter()
                .flat_map(|(from, to)| [from, to])
                .map(|code| ((*code).to_owned(), Asset::Installed))
                .collect(),
            pairs: pairs
                .iter()
                .map(|(from, to)| ((*from).to_owned(), (*to).to_owned()))
                .collect(),
            ..Status::default()
        };
        HashMap::from([("apple".to_owned(), Some(status))])
    }

    #[test]
    fn a_keyed_engine_is_not_ready_until_its_own_requirements_are_met() {
        let mut config = AppConfig::default();
        let mut credentials = CredentialStore::default();
        credentials.set_for_test("qwen", "sk-test");
        credentials.set_for_test("soniox", "sk-test");
        let assets = Assets::new();
        let machine = Machine {
            credentials: &credentials,
            assets: &assets,
        };

        let ready = ready_engines(&config, &machine);
        assert!(!ready["qwen"]);
        assert!(ready["soniox"]);
        assert!(!ready["openai"]);

        config.qwen.workspace_id = "ws-123".into();
        assert!(ready_engines(&config, &machine)["qwen"]);
    }

    /// Two languages whole, with a translation between them, are the least that starts
    /// anything: what a key is to the others. Before its first answer it is not ready.
    #[test]
    fn an_engine_with_assets_is_ready_with_two_languages_whole() {
        let credentials = CredentialStore::default();
        let ready = |assets: &Assets| {
            let machine = Machine {
                credentials: &credentials,
                assets,
            };
            ready_engines(&AppConfig::default(), &machine)["apple"]
        };
        assert!(!ready(&Assets::new()));
        assert!(!ready(&HashMap::from([("apple".to_owned(), None)])));
        assert!(!ready(&HashMap::from([(
            "apple".to_owned(),
            Some(Status::default())
        )])));
        assert!(!ready(&apple_with(&[], &[])));
        assert!(!ready(&apple_with(&["en", "zh"], &[])));
        assert!(!ready(&apple_with(&["en"], &[("en", "zh")])));
        assert!(ready(&apple_with(&["en", "zh"], &[("en", "zh")])));
    }

    /// Both of the route's languages have to be there whole, whether or not translations
    /// are shown: a language is one pack.
    #[test]
    fn a_route_on_an_engine_with_assets_needs_its_languages_installed() {
        let credentials = CredentialStore::default();
        let mut config = AppConfig::default();
        let blocker = |config: &AppConfig, route: &RouteConfig, assets: &Assets| {
            let machine = Machine {
                credentials: &credentials,
                assets,
            };
            route_blocker(route, config, &machine)
        };
        let missing = Some(Blocker::Assets);
        let route = route_on("apple");
        // With no two languages whole the engine is not ready, which is said first.
        assert_eq!(
            blocker(&config, &route, &apple_with(&["en", "zh"], &[])),
            Some(Blocker::NoTranslator)
        );
        let others = apple_with(&["ja", "fr"], &[("ja", "fr")]);
        assert_eq!(blocker(&config, &route, &others), missing);
        let half = apple_with(&["ja", "zh"], &[("ja", "zh"), ("en", "zh")]);
        assert_eq!(blocker(&config, &route, &half), missing);
        let one_way = apple_with(&["en", "zh"], &[("zh", "en")]);
        assert_eq!(blocker(&config, &route, &one_way), missing);
        let whole = apple_with(&["en", "zh"], &[("en", "zh"), ("zh", "en")]);
        assert_eq!(blocker(&config, &route, &whole), None);

        config.overlay.show_translation = false;
        assert_eq!(blocker(&config, &route, &half), missing);
    }

    /// Each language that is not all there is named, so the route's card can point at it.
    #[test]
    fn a_route_names_the_languages_it_still_needs() {
        let route = RouteConfig {
            source_language: "ja".into(),
            ..route_on("apple")
        };
        let assets = apple_with(&["en"], &[("en", "zh"), ("zh", "en")]);
        assert_eq!(route_needs(&route, &assets), ["ja", "zh"]);
        // Both whole and still nothing between them: the target is the one to look at.
        let one_way = apple_with(&["en", "zh"], &[("zh", "en")]);
        assert_eq!(route_needs(&route_on("apple"), &one_way), ["zh"]);
        assert!(route_needs(&route_on("qwen"), &assets).is_empty());
    }

    /// What keeps a model from translating this pair.
    fn pair_error(model: &str, source: &str, target: &str) -> Option<&'static str> {
        let route = RouteConfig {
            model: model.into(),
            source_language: source.into(),
            target_language: target.into(),
            ..RouteConfig::default()
        };
        route_config_error(&route)
    }

    fn route_on(engine: &str) -> RouteConfig {
        RouteConfig {
            engine: engine.into(),
            model: default_model(engine).into(),
            source_language: "en".into(),
            target_language: "zh".into(),
            ..RouteConfig::default()
        }
    }

    /// A translator that cannot start reads as none: with another ready the route picks
    /// again, and with nothing ready there is none to pick.
    #[test]
    fn a_route_whose_translator_cannot_start_has_none() {
        let mut config = AppConfig::default();
        let mut credentials = CredentialStore::default();
        let assets = Assets::new();
        let blocker = |route: &RouteConfig, config: &AppConfig, credentials: &CredentialStore| {
            let machine = Machine {
                credentials,
                assets: &assets,
            };
            route_blocker(route, config, &machine)
        };
        let qwen = route_on("qwen");
        let unset = RouteConfig {
            engine: String::new(),
            model: String::new(),
            ..route_on("qwen")
        };

        // A key alone does not make Qwen ready.
        credentials.set_for_test("qwen", "sk-test");
        for route in [&qwen, &unset] {
            assert_eq!(
                blocker(route, &config, &credentials),
                Some(Blocker::NoTranslator)
            );
        }

        credentials.set_for_test("soniox", "sk-test");
        for route in [&qwen, &unset] {
            assert_eq!(
                blocker(route, &config, &credentials),
                Some(Blocker::Route("chooseTranslator"))
            );
        }

        config.qwen.workspace_id = "ws-123".into();
        assert_eq!(blocker(&qwen, &config, &credentials), None);
    }

    /// Whether the translator can serve them is asked only once it can start at all.
    #[test]
    fn a_route_names_its_languages_once_its_translator_can_start() {
        let route = RouteConfig {
            target_language: "en".into(),
            ..route_on("soniox")
        };
        let mut credentials = CredentialStore::default();
        credentials.set_for_test("soniox", "sk-test");
        let machine = Machine {
            credentials: &credentials,
            assets: &Assets::new(),
        };
        assert_eq!(
            route_blocker(&route, &AppConfig::default(), &machine),
            Some(Blocker::Route("invalidLanguagePair"))
        );
    }

    /// The mapped id becomes part of the hostname, so a typo here is a connection failure.
    #[test]
    fn regions_map_to_their_alibaba_cloud_ids() {
        assert_eq!(qwen_region("beijing"), Some("cn-beijing"));
        assert_eq!(qwen_region("singapore"), Some("ap-southeast-1"));
    }

    /// The picker lets a half-edited route through, so this is the only gate before a dial.
    #[test]
    fn a_route_is_invalid_until_the_whole_combination_works() {
        let soniox = default_model("soniox");
        let qwen = default_model("qwen");
        let openai = default_model("openai");
        let unsupported = Some("unsupportedLanguage");

        assert_eq!(pair_error(soniox, "en", "en"), Some("invalidLanguagePair"));
        // Cantonese is in the interface catalog but outside Soniox's ISO 639-1 set. Either
        // end of the pair being unusable is enough to hold the route back.
        assert_eq!(pair_error(soniox, "yue", "en"), unsupported);
        assert_eq!(pair_error(soniox, "en", "yue"), unsupported);
        assert_eq!(pair_error(soniox, "en", "zh"), None);
        // OpenAI hears far more languages than it speaks, so each end is held to its own set.
        assert_eq!(pair_error(openai, "en", "nl"), unsupported);
        assert_eq!(pair_error(openai, "nl", "en"), None);
        // Qwen takes the whole catalog, so the pair Soniox refused stays valid there.
        assert_eq!(pair_error(qwen, "yue", "en"), None);
    }

    /// A model nobody recognises must not fall through to the "accepts any language" case,
    /// and a route that never got one is held back the same way.
    #[test]
    fn a_route_needs_a_known_model() {
        let retired = "qwen3-livetranslate-flash-realtime";
        assert_eq!(engine_of(retired), None);
        assert_eq!(pair_error(retired, "en", "zh"), Some("noTranslator"));
        assert_eq!(pair_error("", "en", "zh"), Some("noTranslator"));
    }

    #[test]
    fn narrow_models_reject_unsupported_languages() {
        let openai = default_model("openai");
        assert_eq!(pair_error(openai, "en", "ja"), None);
        assert_eq!(pair_error(openai, "en", "nl"), Some("unsupportedLanguage"));
        assert_eq!(pair_error(default_model("qwen"), "en", "nl"), None);
    }

    /// The interface runs the same cases, so its labels and this gate cannot disagree.
    #[test]
    fn language_rules_match_the_shared_cases() {
        #[derive(Deserialize)]
        struct Rule {
            about: String,
            languages: Languages,
            cases: Vec<(String, String, bool)>,
        }
        let rules: Vec<Rule> =
            serde_json::from_str(include_str!("../../tests/fixtures/language-rules.json")).unwrap();
        for rule in rules {
            for (source, target, allowed) in rule.cases {
                let shown = format!("{}: {source} -> {target}", rule.about);
                assert_eq!(rule.languages.allows(&source, &target), allowed, "{shown}");
            }
        }
    }
}
