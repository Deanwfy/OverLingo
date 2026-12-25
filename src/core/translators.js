import CATALOG from './translators.json' with { type: 'json' };

// One entry per model, shared with the backend (notes on the data sit beside its loader in
// translators.rs). A provider with several models contributes several entries, so the
// translator picker is one list grouped by provider and never has to nest a second
// dropdown. `name` spells
// out the product and version exactly as the provider publishes it, and `provider` names
// the engine it runs on: who owns the API key, if it takes one.

// A list is written inline or as the name of a set several models share; null is open.
const resolve = codes => typeof codes === 'string' ? CATALOG.languageSets[codes] : codes;

const TRANSLATORS = CATALOG.models.map(entry => ({
    ...entry,
    languages: {
        ...entry.languages,
        source: resolve(entry.languages.source),
        target: resolve(entry.languages.target),
    },
}));

// Every language some model can hear or produce, so a model brings its languages with it.
export const LANGUAGES = [...new Set(TRANSLATORS.flatMap(entry => [
    ...entry.languages.source ?? [],
    ...entry.languages.target ?? [],
]))];

// Engines in the catalog's order: all of them, or those that run on the device or in the
// cloud.
export function providers(runs) {
    return CATALOG.engines.filter(entry => !runs || entry.runs === runs).map(entry => entry.id);
}

// What an engine is: where it `runs` and whether it takes a `key`.
export function engine(id) {
    return CATALOG.engines.find(entry => entry.id === id);
}

export function translators() {
    return [...TRANSLATORS].sort((left, right) => left.name.localeCompare(right.name));
}

// Every language an engine's models take at one end, 'source' or 'target'.
export function engineLanguages(provider, field) {
    const models = TRANSLATORS.filter(entry => entry.provider === provider);
    return [...new Set(models.flatMap(entry => entry.languages[field] ?? []))];
}

// Where a user goes when they are stuck on a field. Keyed by provider because credentials
// belong to the provider, not the model. Alibaba Cloud publishes separate Chinese and
// English sites; the others are English only.
const DOCS = {
    // Not a document: the 「Translation Languages…」 sheet of System Settings, where they are
    // removed, which Apple lets no app do. The address is the one the system's own download
    // sheet links to; without its query it opens the pane the sheet hangs from.
    apple: {
        translationLanguages: { default: 'x-apple.systempreferences:com.apple.Localization-Settings.extension?translation' },
    },
    qwen: {
        languages: {
            'zh-Hans': 'https://help.aliyun.com/zh/model-studio/qwen3-5-livetranslate-flash-realtime#24e640a87fsrw',
            default: 'https://www.alibabacloud.com/help/en/model-studio/qwen3-5-livetranslate-flash-realtime#24e640a87fsrw',
        },
        apiKey: {
            'zh-Hans': 'https://help.aliyun.com/zh/model-studio/get-api-key',
            default: 'https://www.alibabacloud.com/help/en/model-studio/get-api-key',
        },
        workspaceId: {
            'zh-Hans': 'https://help.aliyun.com/zh/model-studio/obtain-the-app-id-and-workspace-id',
            default: 'https://www.alibabacloud.com/help/en/model-studio/obtain-the-app-id-and-workspace-id',
        },
    },
    openai: {
        languages: {
            default: 'https://developers.openai.com/cookbook/examples/voice_solutions/realtime_translation_guide#supported-languages',
        },
        // The key dashboard is behind a login wall; the quickstart explains how to get there.
        apiKey: { default: 'https://developers.openai.com/api/docs/quickstart' },
    },
    soniox: {
        languages: { default: 'https://soniox.com/docs/stt/concepts/supported-languages' },
        apiKey: { default: 'https://soniox.com/docs/stt/get-started' },
    },
};

// What the empty key field shows: how a provider's keys begin. Soniox's have no prefix,
// only letters and digits.
const KEY_PLACEHOLDERS = { qwen: 'sk-…', openai: 'sk-…', soniox: '123…' };

export function keyPlaceholder(provider) {
    return KEY_PLACEHOLDERS[provider] ?? '';
}

/** Every address the app may send the user to; each has to be allowed in the capabilities. */
export function docsUrls() {
    return Object.values(DOCS).flatMap(topics => Object.values(topics)).flatMap(entry => Object.values(entry));
}

export function docsUrl(provider, topic, locale) {
    const entry = DOCS[provider]?.[topic];
    return entry ? entry[locale] ?? entry.default : '';
}

// Mirrors default_model() in translators.rs.
export function defaultModel(provider) {
    return TRANSLATORS.find(entry => entry.provider === provider && entry.default)?.id ?? '';
}

export function translator(id) {
    return TRANSLATORS.find(entry => entry.id === id);
}

// Whether one end of a route, 'source' or 'target', can be `code` on this model. A route
// with no model yet restricts nothing, so its language pickers still offer everything.
export function accepts(id, field, code) {
    const supported = translator(id)?.languages[field];
    return !supported || supported.includes(code);
}

// Mirrors Languages::allows in translators.rs; both run tests/fixtures/language-rules.json.
export function allows(languages, source, target) {
    const within = (codes, code) => !codes || codes.includes(code);
    return within(languages.source, source)
        && within(languages.target, target)
        && within(languages.pairs?.[target], source);
}

export function supportsPair(id, source, target) {
    const languages = translator(id)?.languages;
    return !languages || allows(languages, source, target);
}
