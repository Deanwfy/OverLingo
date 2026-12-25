import assert from 'node:assert/strict';
import test from 'node:test';

import RULES from './fixtures/language-rules.json' with { type: 'json' };
import { languageList, languageName } from '../src/core/languages.js';
import {
    LANGUAGES, allows, defaultModel, docsUrls, engine, providers, supportsPair, translators,
} from '../src/core/translators.js';
import CAPABILITIES from '../src-tauri/capabilities/default.json' with { type: 'json' };

test('the language list gathers every model without repeats', () => {
    assert.equal(new Set(LANGUAGES).size, LANGUAGES.length);
    // Only Soniox has Welsh and only OpenAI has Esperanto.
    assert.ok(LANGUAGES.includes('cy'));
    assert.ok(LANGUAGES.includes('eo'));
});

// A code the platform cannot name is almost always a typo in the catalog.
test('every catalog language has a name in every interface language', () => {
    for (const locale of ['en', 'es', 'zh-Hans', 'ja', 'ko', 'vi']) {
        for (const code of LANGUAGES) {
            assert.notEqual(languageName(code, locale), code, `${locale}:${code}`);
        }
    }
});

test('language rules match the shared cases', () => {
    for (const rule of RULES) {
        for (const [source, target, allowed] of rule.cases) {
            assert.equal(allows(rule.languages, source, target), allowed, `${rule.about}: ${source} -> ${target}`);
        }
    }
});

test('named sets resolve, and a route without a model restricts nothing', () => {
    assert.equal(supportsPair(defaultModel('qwen'), 'yue', 'en'), true);
    assert.equal(supportsPair(defaultModel('soniox'), 'yue', 'en'), false);
    assert.equal(supportsPair('', 'yue', 'en'), true);
});

test('every model runs on an engine the catalog describes', () => {
    for (const entry of translators()) assert.ok(engine(entry.provider), entry.id);
    assert.deepEqual(providers('device'), ['apple']);
    assert.deepEqual(providers('cloud'), ['openai', 'qwen', 'soniox']);
});

test('the on-device model offers only languages it both hears and translates', () => {
    const apple = defaultModel('apple');
    assert.equal(supportsPair(apple, 'en', 'zh'), true);
    assert.equal(supportsPair(apple, 'yue', 'en'), false);
    assert.equal(supportsPair(apple, 'en', 'yue'), false);
});

test('Qwen defaults to 3.8', () => {
    assert.equal(defaultModel('qwen'), 'qwen3.8-livetranslate-flash-realtime');
});

test('several languages are joined as the locale joins a list', () => {
    assert.equal(languageList(['ja', 'en'], 'en'), 'Japanese and English');
    assert.equal(languageList(['ja'], 'zh-Hans'), '日语');
});

// A link the capabilities do not allow opens nothing, and says nothing.
test('every link the app offers is one it may open', () => {
    const opener = CAPABILITIES.permissions.find(entry => entry.identifier === 'opener:allow-open-url');
    const allowed = opener.allow.map(({ url }) => new RegExp(
        `^${url.split('*').map(part => part.replace(/[.+?^${}()|[\]\\]/g, '\\$&')).join('.*')}$`,
    ));
    for (const url of docsUrls()) {
        assert.ok(allowed.some(pattern => pattern.test(url)), url);
    }
});
