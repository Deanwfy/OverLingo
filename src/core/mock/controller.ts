import { DEFAULT_CONFIG } from '../../app/defaults';
import { translated } from '../../app/packs';
import { noFailure, ROUTE_IDS } from '../../app/types';
import type {
    AppConfig,
    ControllerAction,
    ControllerSnapshot,
    LocaleSetting,
    MainView,
    PacksWanted,
    ResolvedLocale,
    RouteId,
    TranscriptTurn,
} from '../../app/types';
import type { Surface } from '../runtime';
import { translator } from '../translators.js';
import { locale } from '../i18n.js';
import { cancel, download, install, previewAssets, readyAssets, remove, routeNeeds } from './assets';
import { announceRecord } from './chrome';
import { readyEngines } from './keys';
import { saveSession } from './sessions';
import { readJson, writeJson } from './storage';

type Command = Extract<ControllerAction, { type: 'translation' }>['command'];
type PreviewRoute = Omit<ControllerSnapshot['routes'][RouteId], 'turns'> & {
    /** When a turn began and ended, in milliseconds since the start, as the Rust journal keeps them. */
    turns: Array<TranscriptTurn & { began: number; ended: number }>;
};
/** The snapshot every surface is sent, plus what only the preview needs to remember. */
export interface PreviewState extends Omit<ControllerSnapshot, 'routes'> {
    routes: Record<RouteId, PreviewRoute>;
    startedAt?: string;
}
type Handler = (snapshot: ControllerSnapshot) => void;

const subscribers = new Map<Surface, Handler>();
let controllerState: PreviewState | undefined;
let timers: number[] = [];

export async function subscribeController(surface: Surface, handler: Handler) {
    subscribers.set(surface, handler);
    handler(structuredClone(snapshot()));
    // `?autostart` lets scripts/record-demo.mjs open the overlay straight into the demo.
    if (!autostarted && demoParams().has('autostart')) {
        autostarted = true;
        setTranslation('start');
    }
    return () => subscribers.delete(surface);
}

const demoParams = () => new URLSearchParams(location.search);
// `?scene=video` plays a single-route scene; anything else is the two-way meeting.
const demoScene = () => (demoParams().get('scene') === 'video' ? 'video' : 'meeting');
// `?layout=merged` shows both routes on one timeline for this load only.
const demoLayout = () => (demoParams().get('layout') === 'merged' ? 'merged' : null);
// `?fail=system` fails that route once the demo is running, with a message long enough to wrap.
const demoFailure = () => demoParams().get('fail');
// `?at=2026-03-12T10:05` starts the session then instead of now, so a recording dates the same.
const demoStart = () => new Date(demoParams().get('at') ?? Date.now());
// `?speed=0.25` slows the demo so every frame can be captured; timing is scaled back on encode.
const demoSpeed = () => Number(demoParams().get('speed')) || 1;
let autostarted = false;

// `?packs=apple:ja,fr` lands on the services page as the route card's link does.
export function onMainPage(handler: (page: MainView, packs: PacksWanted | null) => void) {
    const [engine, languages] = demoParams().get('packs')?.split(':') ?? [];
    if (engine) handler('services', { engine, languages: languages ? languages.split(',') : [] });
    return () => {};
}

export async function sendControllerAction(request: ControllerAction) {
    const state = snapshot();
    switch (request.type) {
        case 'toggleOverlay':
            state.overlayVisible = !state.overlayVisible;
            state.config.enabled = state.overlayVisible;
            break;
        case 'showOverlay':
            state.overlayVisible = Boolean(request.visible);
            state.config.enabled = state.overlayVisible;
            break;
        case 'hide':
            state.overlayVisible = false;
            state.config.enabled = false;
            break;
        case 'settings':
            Object.assign(state.config, request.patch);
            break;
        case 'route':
            state.routes[request.routeId].config.enabled = request.enabled;
            break;
        case 'retryRoute': {
            const route = state.routes[request.routeId];
            route.state = 'connecting';
            route.error = noFailure();
            break;
        }
        case 'routeSettings': {
            const route = state.routes[request.routeId].config;
            Object.assign(route, request.patch);
            route.engine = translator(route.model)?.provider ?? route.engine;
            break;
        }
        case 'qwenSettings':
            Object.assign(state.qwen, request.patch);
            break;
        case 'locale':
            state.preferredLocale = request.locale;
            state.locale = resolved(request.locale);
            break;
        case 'capture':
            updateCapture(state, request.bundleId);
            break;
        case 'microphoneDevice':
            state.audio.microphone.device = request.device === 'default' ? null : request.device;
            break;
        case 'requestCaptureOptions':
            Object.assign(state.capture, structuredClone(CAPTURE));
            break;
        case 'refreshAssets':
            return;
        case 'installAsset':
            install(state.assets[request.engine], request.language, assetsChanged);
            return;
        case 'removePack': {
            // As in the backend, a pack waits for its translation to leave the system first.
            const { status } = state.assets[request.engine];
            if (!status || !translated(status, request.language)) {
                remove(state.assets[request.engine], request.language, assetsChanged);
            }
            return;
        }
        case 'cancelAsset':
            cancel(state.assets[request.engine], request.language, assetsChanged);
            return;
        case 'downloadTranslation':
            download(state.assets[request.engine], request.language, assetsChanged);
            return;
        case 'toggleTranslation':
            setTranslation(state.translationState === 'stopped' ? 'start' : 'stop');
            return;
        case 'translation':
            setTranslation(request.command);
            return;
        case 'exit':
            break;
        default:
            request satisfies never;
    }
    persistConfig(state);
    broadcast();
}

const CAPTURE = {
    applications: [
        { bundleId: 'us.zoom.xos', name: 'Zoom' },
        { bundleId: 'com.apple.Safari', name: 'Safari' },
    ],
    microphones: ['MacBook Pro Microphone', 'AirPods Pro'],
};

const resolved = (setting: LocaleSetting) => (setting === 'auto' ? locale() : setting) as ResolvedLocale;

// A workspace ID for a first visit, so Qwen's settings row has something saved to show.
const DEMO_WORKSPACE_ID = 'llm-preview';

/** Ready by its key, or by what it has installed. */
const ready = (assets: ControllerSnapshot['assets']) => ({ ...readyEngines(), ...readyAssets(assets) });

/** The provider keys changed: readiness follows them. */
export function keysChanged() {
    const state = snapshot();
    state.readyEngines = ready(state.assets);
    broadcast();
}

const assetsChanged = keysChanged;

function snapshot(): PreviewState {
    if (controllerState) return controllerState;
    const saved = readJson<AppConfig>('overlingo-config');
    // A config an older preview wrote may not have the shape the app reads now.
    const config = saved?.schemaVersion === DEFAULT_CONFIG.schemaVersion ? saved : {
        ...structuredClone(DEFAULT_CONFIG),
        qwen: { ...DEFAULT_CONFIG.qwen, workspaceId: DEMO_WORKSPACE_ID },
    };
    const route = (routeId: RouteId): PreviewRoute => ({
        config: structuredClone(config.routes[routeId]),
        state: 'stopped',
        error: noFailure(),
        needs: [],
        turns: [],
        draft: { original: '', translation: '' },
    });
    if (demoScene() === 'video') config.routes.microphone.enabled = false;
    config.overlay.layout = demoLayout() ?? config.overlay.layout;
    const demo = demoParams().has('autostart');
    const assets = previewAssets();
    controllerState = {
        locale: resolved(config.locale),
        preferredLocale: config.locale,
        translationState: 'stopped',
        overlayVisible: true,
        config: structuredClone(config.overlay),
        // The demo listens to Zoom through AirPods, so the settings panel has something to show.
        audio: demo
            ? { system: { scope: 'application', application: CAPTURE.applications[0] }, microphone: { device: CAPTURE.microphones[1] } }
            : structuredClone(config.audio),
        qwen: structuredClone(config.qwen),
        capture: { capabilities: { applicationCapture: true }, applications: [], microphones: [], loading: false },
        readyEngines: ready(assets),
        assets,
        routes: {
            system: route('system'),
            microphone: route('microphone'),
        },
        startBlock: null,
        notice: null,
    };
    return controllerState;
}

let refusals = 0;

function haltDemo() {
    timers.forEach(clearTimeout);
    timers = [];
    demoRun += 1;
}

function setTranslation(command: Command) {
    const state = snapshot();
    if (command === 'stop' || command === 'pause') {
        haltDemo();
        state.translationState = command === 'pause' ? 'paused' : 'stopped';
        if (command === 'stop') {
            if (Object.values(state.routes).some(route => route.turns.length > 0)) announceRecord(true);
            saveSession(state, demoParams().has('autostart') ? SCENE_TITLES[demoScene()] : null);
            for (const route of Object.values(state.routes)) {
                route.turns = [];
                route.draft = { original: '', translation: '' };
            }
        }
        broadcast();
        return;
    }
    if (command === 'resume') {
        state.translationState = 'running';
        for (const route of Object.values(state.routes)) {
            if (route.state !== 'failed') continue;
            route.state = 'live';
            route.error = noFailure();
        }
    } else if (command === 'start') {
        const lacking = ROUTE_IDS.find(routeId => state.routes[routeId].needs.length);
        if (lacking) {
            refusals += 1;
            state.startBlock = { attempt: refusals, place: 'route', id: lacking, code: 'languagePackMissing' };
            broadcast();
            return;
        }
        state.translationState = 'starting';
        state.overlayVisible = true;
        state.config.enabled = true;
        state.startedAt = demoStart().toISOString();
        timers.push(setTimeout(() => {
            state.translationState = 'running';
            const failing: PreviewRoute | undefined = state.routes[demoFailure() as RouteId];
            if (failing) {
                failing.state = 'failed';
                failing.error = {
                    code: null,
                    message: 'Arrearage: Access denied, please make sure your account is in good standing.',
                };
                // Like the app: the session fails once no route in use is left standing.
                const standing = Object.values(state.routes)
                    .some(route => route.config.enabled && route.state !== 'failed');
                if (!standing) {
                    state.translationState = 'failed';
                    haltDemo();
                }
            }
            broadcast();
        }, 180));
        playDemo(state);
    }
    broadcast();
}

// Sessions the demo saves get a name instead of the timestamp the app would use.
const SCENE_TITLES = { meeting: 'Launch timeline sync', video: 'Lip-sync video' };

// Each route picks its original from its source language and its translation from its target.
const DEMO_SCENES: Record<'meeting' | 'video', Array<[RouteId, Record<string, string>]>> = {
    // A two-way meeting: the other side over system audio, the user on the microphone.
    meeting: [
        ['system', {
            en: "Thanks for joining. Let's go over the launch timeline.",
            zh: '感谢参加。我们过一下发布时间线。',
        }],
        ['system', {
            en: "We're aiming for the beta next Friday, if QA signs off.",
            zh: '如果 QA 通过，我们计划下周五发 beta。',
        }],
        ['microphone', {
            en: 'Sure, the translations will be done this week.',
            zh: '可以，翻译这周就能交。',
        }],
        ['system', {
            en: 'Can your side have the localized strings ready by then?',
            zh: '你们那边能在那之前把本地化文案准备好吗？',
        }],
        ['microphone', {
            en: "The strings are fine. But the font license isn't confirmed yet, it may take another two days.",
            zh: '文案没问题。但字体授权还没确认，可能要再等两天。',
        }],
        ['system', {
            en: "Okay, let's lock the date and revisit the font on Wednesday.",
            zh: '好，那先定下日期，字体的事周三再看。',
        }],
    ],
    // A video with no subtitles, system audio only.
    video: [
        ['system', {
            en: "You've probably seen this online: why does it always feel like the voice doesn't match the mouth when someone on screen is talking?",
            zh: '在互联网上你应该多多少少看过这样的，为什么总感觉屏幕里这个人说话的时候他的声音和嘴对不上？',
        }],
        ['system', {
            en: 'Everyone has wondered about this. So in this video we looked into it properly.',
            zh: '所有人都有这个疑惑。所以这个视频我们认真地调研了一下。',
        }],
    ],
};

let demoRun = 0;
const isCjk = (text: string) => /[㐀-鿿]/.test(text);
// Roughly how the providers stream: Latin text by word, CJK by short runs of characters.
const pieces = (text: string) => (isCjk(text) ? text.match(/.{1,3}/g) ?? [] : text.split(/(?<=\s)/));

async function playDemo(state: PreviewState) {
    const run = ++demoRun;
    // The session clock is advanced by these waits, never read from a timer, so every time
    // the demo produces is the same on every run however late the browser's timers fire.
    const started = Date.parse(state.startedAt ?? '');
    let clock = 0;
    const wait = async (ms: number) => {
        await new Promise(resolve => timers.push(setTimeout(resolve, ms / demoSpeed())));
        clock += ms;
    };
    await wait(1500);
    for (const [routeId, text] of DEMO_SCENES[demoScene()]) {
        if (run !== demoRun) return;
        const route = state.routes[routeId];
        const speaks = (language: string) => text[language] ?? text.en;
        const original = speaks(route.config.sourceLanguage);
        const translation = speaks(route.config.targetLanguage);
        const latin = !isCjk(original);
        const began = clock;
        for (const piece of pieces(original)) {
            route.draft.original += piece;
            broadcast();
            await wait(latin ? 110 : 140);
        }
        await wait(350);
        for (const piece of pieces(translation)) {
            route.draft.translation += piece;
            broadcast();
            await wait(latin ? 90 : 60);
        }
        if (run !== demoRun) return;
        route.turns.push({
            type: 'turn',
            routeId,
            original,
            translation,
            timestamp: new Date(started + clock).toISOString(),
            began,
            ended: clock,
            ...route.config,
        });
        route.draft = { original: '', translation: '' };
        broadcast();
        await wait(900);
    }
    await wait(4000);
    if (run === demoRun) document.documentElement.dataset.demoFinished = 'true';
}

function updateCapture(state: PreviewState, bundleId: string) {
    const application = state.capture.applications.find(item => item.bundleId === bundleId) ?? null;
    state.audio.system = bundleId === 'all'
        ? { scope: 'all', application: null }
        : { scope: 'application', application };
}

function persistConfig(state: PreviewState) {
    const config: AppConfig = {
        schemaVersion: 1,
        locale: state.preferredLocale,
        audio: state.audio,
        routes: {
            system: state.routes.system.config,
            microphone: state.routes.microphone.config,
        },
        overlay: state.config,
        qwen: state.qwen,
    };
    writeJson('overlingo-config', config);
}

function broadcast() {
    const current = snapshot();
    const lacking = ROUTE_IDS.filter(routeId => {
        const route = current.routes[routeId];
        route.needs = route.config.enabled ? routeNeeds(route.config, current) : [];
        return route.needs.length > 0;
    });
    // A refusal stands only until the start it refused would go through.
    if (!lacking.length) current.startBlock = null;
    const state = structuredClone(current);
    for (const handler of subscribers.values()) handler(state);
}
