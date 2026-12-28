import type { AssetState, ControllerSnapshot, EngineAssets, RouteConfig } from '../../app/types';
import { whole } from '../../app/packs';
import { engineLanguages, supportsPair, translator } from '../translators.js';
import { demoDelay } from './demo';

const ENGINE = 'apple';
const INSTALLED = ['en', 'zh'];
// Half a pack: recognised, its translation never downloaded.
const HEARD = [...INSTALLED, 'pt'];

/** The on-device engine as a Mac with English and Chinese installed reports it. */
export function previewAssets(): ControllerSnapshot['assets'] {
    const states = (codes: string[], installed: string[]): Record<string, AssetState> => Object.fromEntries(
        codes.map(code => [code, installed.includes(code) ? 'installed' : 'downloadable']),
    );
    return {
        [ENGINE]: {
            status: {
                available: true,
                recognition: states(engineLanguages(ENGINE, 'source'), HEARD),
                // Chinese is held by something else, as a language the system uses is.
                reserved: ['en', 'pt'],
                translation: states(engineLanguages(ENGINE, 'target'), INSTALLED),
                pairs: [['en', 'zh'], ['zh', 'en']],
            },
            installing: {},
            removing: [],
            arriving: [],
            downloading: false,
        },
    };
}

/** Ready with two languages whole, as the backend has it. */
export function readyAssets(assets: ControllerSnapshot['assets']): ControllerSnapshot['readyEngines'] {
    return Object.fromEntries(Object.entries(assets).map(([engine, { status }]) => [
        engine,
        Boolean(status?.available && status.pairs.some(pair => pair.every(code => whole(status, code)))),
    ]));
}

/** The languages a route still needs downloaded, as the backend names them: both whole. */
export function routeNeeds(route: RouteConfig, state: ControllerSnapshot): string[] {
    const engine = translator(route.model)?.provider ?? '';
    const status = state.assets[engine]?.status;
    const { sourceLanguage: source, targetLanguage: target } = route;
    if (!status?.available || source === target || !supportsPair(route.model, source, target)) return [];
    const needs = [source, target].filter(language => !whole(status, language));
    if (!needs.length && !status.pairs.some(([from, to]) => from === source && to === target)) needs.push(target);
    return needs;
}

const installs = new Map<string, ReturnType<typeof setInterval>>();

/** A recognition asset arrives over a second and a half, reporting as the real one does. */
export function install(assets: EngineAssets, language: string, changed: () => void) {
    if (!assets.status || language in assets.installing) return;
    // Still on the device: holding it again is all there is to do.
    if (assets.status.recognition[language] === 'installed') {
        if (!assets.status.reserved.includes(language)) assets.status.reserved.push(language);
        changed();
        return;
    }
    assets.installing[language] = 0;
    const timer = setInterval(() => {
        assets.installing[language] += 0.2;
        if (assets.installing[language] >= 1) {
            clearInterval(timer);
            delete assets.installing[language];
            assets.status!.recognition[language] = 'installed';
            assets.status!.reserved.push(language);
        }
        changed();
    }, demoDelay(300));
    installs.set(language, timer);
    changed();
}

/** Stopping an install gives the language up, as the backend does. */
export function cancel(assets: EngineAssets, language: string, changed: () => void) {
    if (!(language in assets.installing)) return;
    clearInterval(installs.get(language));
    delete assets.installing[language];
    remove(assets, language, changed);
}

/** Letting go is quick. The system deletes the file later, in its own time. */
export function remove(assets: EngineAssets, language: string, changed: () => void) {
    const status = assets.status;
    if (!status || assets.removing.includes(language)) return;
    assets.removing.push(language);
    setTimeout(() => {
        assets.removing = assets.removing.filter(code => code !== language);
        status.reserved = status.reserved.filter(code => code !== language);
        changed();
        setTimeout(() => {
            if (status.reserved.includes(language)) return;
            status.recognition[language] = 'downloadable';
            changed();
        }, demoDelay(4000));
    }, demoDelay(600));
    changed();
}

/** Stands in for the system's sheet, then for the system downloading what was asked of it. */
export function download(assets: EngineAssets, language: string, changed: () => void) {
    const status = assets.status;
    if (!status || assets.downloading || status.translation[language] !== 'downloadable') return;
    assets.downloading = true;
    setTimeout(() => {
        assets.downloading = false;
        assets.arriving.push(language);
        changed();
        setTimeout(() => {
            assets.arriving = assets.arriving.filter(code => code !== language);
            const others = Object.keys(status.translation).filter(code => status.translation[code] === 'installed');
            status.translation[language] = 'installed';
            for (const other of others) status.pairs.push([language, other], [other, language]);
            changed();
        }, demoDelay(2500));
    }, demoDelay(1200));
    changed();
}
