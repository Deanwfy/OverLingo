export type LocaleSetting = 'auto' | 'en' | 'es' | 'ja' | 'ko' | 'vi' | 'zh-Hans';
export type ResolvedLocale = Exclude<LocaleSetting, 'auto'>;
export type RouteId = 'system' | 'microphone';
export const ROUTE_IDS: RouteId[] = ['system', 'microphone'];

/** The mark a route goes by wherever its name would take too much room. */
export const routeIcon = (routeId?: RouteId) => (routeId === 'microphone' ? 'mic' : 'speaker');
export type TranslationState = 'stopped' | 'starting' | 'running' | 'paused' | 'failed';
export type RouteState = 'stopped' | 'connecting' | 'live' | 'reconfiguring' | 'reconnecting' | 'failed';
export type MainView = 'services' | 'history' | 'general';
/** The two panels the subtitle toolbar opens. */
export type OverlayPanel = 'translation' | 'settings';
/** Where the panel's window was put, and the number its webview reports it painted with. */
export type PanelShown = { below: boolean; generation: number };
export type OverlayLayout = 'split' | 'merged';

export interface RouteConfig {
    enabled: boolean;
    input: 'system' | 'microphone';
    /** A provider id from the model catalog. */
    engine: string;
    model: string;
    sourceLanguage: string;
    targetLanguage: string;
}

export interface ApplicationReference {
    bundleId: string;
    name: string;
}

export interface CaptureCapabilities {
    applicationCapture: boolean;
}

export interface AppConfig {
    schemaVersion: number;
    locale: LocaleSetting;
    audio: {
        system: {
            scope: 'all' | 'application';
            application: ApplicationReference | null;
        };
        microphone: {
            device: string | null;
        };
    };
    routes: Record<RouteId, RouteConfig>;
    overlay: {
        enabled: boolean;
        opacity: number;
        fontScale: number;
        alwaysOnTop: boolean;
        clickThrough: boolean;
        showOriginal: boolean;
        showTranslation: boolean;
        layout: OverlayLayout;
        frame: { x: number; y: number; width: number; height: number } | null;
    };
    qwen: {
        region: 'beijing' | 'singapore';
        workspaceId: string;
    };
}

export interface OverlaySettingsPatch {
    opacity?: number;
    fontScale?: number;
    alwaysOnTop?: boolean;
    clickThrough?: boolean;
    showOriginal?: boolean;
    showTranslation?: boolean;
    layout?: OverlayLayout;
}

export type ControllerAction =
    | { type: 'settings'; patch: OverlaySettingsPatch }
    | { type: 'route'; routeId: RouteId; enabled: boolean }
    | { type: 'routeSettings'; routeId: RouteId; patch: Partial<Pick<RouteConfig, 'model' | 'sourceLanguage' | 'targetLanguage'>> }
    | { type: 'retryRoute'; routeId: RouteId }
    | { type: 'qwenSettings'; patch: Partial<AppConfig['qwen']> }
    | { type: 'locale'; locale: LocaleSetting }
    | { type: 'capture'; bundleId: string }
    | { type: 'microphoneDevice'; device: string }
    | { type: 'requestCaptureOptions' }
    | { type: 'refreshAssets' }
    | { type: 'installAsset'; engine: string; language: string }
    | { type: 'removePack'; engine: string; language: string }
    | { type: 'cancelAsset'; engine: string; language: string }
    | { type: 'downloadTranslation'; engine: string; language: string; prompt: string }
    | { type: 'translation'; command: 'start' | 'pause' | 'resume' | 'stop' }
    | { type: 'toggleTranslation' }
    | { type: 'toggleOverlay' }
    | { type: 'showOverlay'; visible: boolean }
    | { type: 'hide' }
    | { type: 'exit' };

export type OverlayAction = Extract<ControllerAction, {
    type: 'settings' | 'route' | 'routeSettings' | 'retryRoute' | 'capture' | 'microphoneDevice' | 'requestCaptureOptions'
        | 'refreshAssets' | 'translation' | 'hide';
}>;

/** Each provider's stored key by provider id, masked by the backend; empty when there is none. */
export type MaskedKeys = Record<string, string>;

/** An engine's language packs the services page is asked to show, `languages` marked as wanted. */
export interface PacksWanted {
    engine: string;
    languages: string[];
}

export type AssetState = 'installed' | 'downloadable' | 'unsupported';

/** What an engine that installs its own assets has on this machine. */
export interface EngineAssets {
    /** Null until the engine has answered. */
    status: {
        /** False where the engine cannot run at all. */
        available: boolean;
        recognition: Record<string, AssetState>;
        /** The languages whose recognition asset this app holds, and so can remove. */
        reserved: string[];
        translation: Record<string, AssetState>;
        /** Each `[source, target]` whose translation is installed. */
        pairs: Array<[string, string]>;
    } | null;
    /** Language → how far its recognition asset is, as a fraction. */
    installing: Record<string, number>;
    /** Languages being given up, while the engine lets go of them. */
    removing: string[];
    /** Languages whose translation the system is downloading. It gives no progress. */
    arriving: string[];
    /** The system's download sheet for translation languages is open. */
    downloading: boolean;
}

export interface TranscriptTurn {
    type?: 'draft' | 'turn';
    routeId: RouteId;
    original: string;
    translation: string;
    timestamp: string | number;
    engine?: string;
    model?: string;
    sourceLanguage?: string;
    targetLanguage?: string;
}

export interface TranscriptDraft {
    original: string;
    translation: string;
}

export interface TranscriptUpdate extends TranscriptTurn {
    type: 'draft' | 'turn';
}

/** Why an engine failed, in its own words, under a code where the interface has words for it. */
export interface Failure {
    code: string | null;
    message: string;
}

export const noFailure = (): Failure => ({ code: null, message: '' });

export interface RouteRuntimeState {
    state: RouteState;
    error: Failure;
}

export interface ControllerSnapshot {
    locale: ResolvedLocale;
    preferredLocale: LocaleSetting;
    translationState: TranslationState;
    overlayVisible: boolean;
    config: AppConfig['overlay'];
    audio: AppConfig['audio'];
    qwen: AppConfig['qwen'];
    capture: {
        capabilities: CaptureCapabilities;
        applications: ApplicationReference[];
        microphones: string[];
        loading: boolean;
    };
    readyEngines: Record<string, boolean>;
    /** By engine, for those that install assets and belong on this platform. */
    assets: Record<string, EngineAssets>;
    routes: Record<RouteId, {
        config: RouteConfig;
        state: RouteState;
        error: Failure;
        /** The languages it needs downloaded before it can start; none while it is off. */
        needs: string[];
        turns: TranscriptTurn[];
        draft: TranscriptDraft;
    }>;
    startBlock: StartBlock | null;
    notice: ({ id: number } & Failure) | null;
}

/**
 * A start that was refused: why, and where it is put right. It stays until that start
 * would go through, and names whatever is in the way by then.
 */
export type StartBlock = {
    /** Numbers the refusals, so another press can be told from a republish. */
    attempt: number;
} & (
    | {
        /** A route's card in the subtitle panel; every card when no route is named. */
        place: 'route';
        id: RouteId | null;
        code: 'chooseAudioSource' | 'chooseTranslator' | 'invalidLanguagePair' | 'unsupportedLanguage'
            | 'languagePackMissing';
    }
    | {
        /** The main window's translator page: none is set up, so there is none to choose. */
        place: 'translators';
        /** Also the key of the message shown there. */
        code: 'noTranslator';
    }
);

export type SessionExportFormat = 'text' | 'srt';
export type SessionExportMode = 'source' | 'target' | 'both';

export interface SessionSummary {
    id: string;
    title: string;
    created_at: string;
    duration_sec: number;
}

export interface SessionSegment {
    ts: string;
    route_id?: RouteId;
    src: string;
    tgt: string;
}

export interface SessionDetail {
    json: {
        chunks: Array<{ segments: SessionSegment[] }>;
    };
}

/**
 * The backend commands the frontend calls by name. The app and the browser preview's fake
 * backend are both typed by this, so neither can answer a command the other does not know.
 */
export interface Commands {
    get_credential_status: { args: void; result: MaskedKeys };
    set_provider_credential: { args: { provider: string; secret: string }; result: MaskedKeys };
    list_sessions: { args: void; result: SessionSummary[] };
    read_session: { args: { id: string }; result: SessionDetail };
    rename_session: { args: { id: string; title: string }; result: null };
    export_sessions: {
        args: {
            ids: string[];
            format: SessionExportFormat;
            mode: SessionExportMode;
            labels: Record<RouteId, string>;
        };
        /** False when the user dismissed the dialog. */
        result: boolean;
    };
    delete_sessions: { args: { ids: string[] }; result: null };
    test_connection: { args: { provider: string }; result: ConnectionVerdict };
}

/** What a service said to the key it was shown; `failed` is everything that is not about the key. */
export type ConnectionVerdict = 'ok' | 'keyRejected' | 'failed';

export type UpdateStage =
    | 'idle'
    | 'checking'
    | 'upToDate'
    | 'available'
    | 'downloading'
    | 'ready'
    | 'failed';

export interface UpdateStatus {
    stage: UpdateStage;
    currentVersion: string;
    version: string | null;
    progress: number | null;
    error: string | null;
    autoCheck: boolean;
    /** False when this copy was installed by a package the updater cannot replace. */
    installable: boolean;
}
