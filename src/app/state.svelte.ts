import { ConfirmState } from './confirm.svelte';
import { DEFAULT_CONFIG, DEFAULT_UPDATE_STATUS } from './defaults';
import { HistoryState } from './history.svelte';
import { translated, type PackPart } from './packs';
import { readableRuntimeError } from '../core/errors.js';
import { currentLocale, setLocale, t } from '../core/locale.svelte';
import { languageName } from '../core/languages.js';
import {
    checkForUpdates,
    downloadUpdate,
    getAutostartStatus,
    getUpdateStatus,
    installUpdate,
    invoke,
    onMainPage,
    onUpdateFocus,
    onUpdateStatus,
    openAutostartSettings,
    openExternal,
    REPOSITORY_URL,
    sendControllerAction,
    setAutoCheckUpdates,
    setAutostartEnabled,
    subscribeController,
} from '../core/runtime.js';
import type { AutostartStatus } from '../core/runtime.js';
import { ROUTE_IDS } from './types';
import type {
    AppConfig,
    ConnectionVerdict,
    ControllerSnapshot,
    EngineAssets,
    MaskedKeys,
    MainView,
    PacksWanted,
    RouteConfig,
    RouteId,
    RouteRuntimeState,
    TranscriptDraft,
    TranscriptTurn,
    TranslationState,
    UpdateStatus,
} from './types';

const emptyDrafts = (): Record<RouteId, TranscriptDraft> => ({
    system: { original: '', translation: '' },
    microphone: { original: '', translation: '' },
});

const emptyRouteStates = (): Record<RouteId, RouteRuntimeState> => ({
    system: { state: 'stopped', error: '' },
    microphone: { state: 'stopped', error: '' },
});

export class AppState {
    config = $state<AppConfig>(structuredClone(DEFAULT_CONFIG) as AppConfig);
    credentials = $state<MaskedKeys>({});
    readyEngines = $state<Record<string, boolean>>({});
    assets = $state.raw<Record<string, EngineAssets>>({});
    /** Packs the user asked to remove, as `engine language`, until their translation is gone. */
    private leaving = new Set<string>();
    private assetsSeen = '';
    loading = $state(true);
    autostartStatus = $state<AutostartStatus>('disabled');
    autostartLoading = $state(false);
    view = $state<MainView>('services');
    /** The language packs the subtitle window sent the user here for, until the page is left. */
    packsWanted = $state<PacksWanted | null>(null);
    translationState = $state<TranslationState>('stopped');
    routeStates = $state<Record<RouteId, RouteRuntimeState>>(emptyRouteStates());
    turns = $state<Record<RouteId, TranscriptTurn[]>>({ system: [], microphone: [] });
    drafts = $state<Record<RouteId, TranscriptDraft>>(emptyDrafts());
    overlayVisible = $state(false);
    toastMessage = $state('');
    toastIsError = $state(false);
    /** Apart from the message, which stays readable while the toast fades out. */
    toastVisible = $state(false);
    // Only ever replaced whole, so no need for a deep proxy.
    update = $state.raw<UpdateStatus>(DEFAULT_UPDATE_STATUS);
    confirm = new ConfirmState();
    history = new HistoryState({
        notify: (message, error) => this.notify(message, error),
        readableError: error => this.readableError(error),
        routeName: routeId => this.routeName(routeId),
    });

    private toastTimer: ReturnType<typeof setTimeout> | null = null;
    private unsubscribeController: (() => void) | null = null;
    private unsubscribePage: (() => void) | null = null;
    private unsubscribeUpdates: Array<() => void> = [];
    private lastNoticeId = 0;
    private lastRefusal = 0;

    get autostartEnabled() {
        return this.autostartStatus === 'enabled';
    }

    get autostartNeedsApproval() {
        return this.autostartStatus === 'requiresApproval';
    }

    get updateBusy() {
        return ['checking', 'downloading'].includes(this.update.stage);
    }

    // An update in hand, whatever step it is at.
    get updatePending() {
        return ['available', 'downloading', 'ready'].includes(this.update.stage);
    }

    get translationActive() {
        return ['starting', 'running', 'paused'].includes(this.translationState);
    }

    get resolvedLocale() {
        return currentLocale();
    }

    async init() {
        try {
            const [credentials, autostart, unsubscribe, unsubscribePage] = await Promise.all([
                invoke('get_credential_status'),
                getAutostartStatus().catch((): AutostartStatus => 'disabled'),
                subscribeController(
                    'main',
                    (snapshot: ControllerSnapshot) => this.applyControllerSnapshot(snapshot),
                ),
                onMainPage((page: MainView, packs: PacksWanted | null) => {
                    this.packsWanted = packs;
                    void this.setView(page);
                }),
            ]);
            this.credentials = credentials;
            this.autostartStatus = autostart;
            this.unsubscribeController = unsubscribe;
            this.unsubscribePage = unsubscribePage;
            void this.watchUpdates();
        } catch (error) {
            this.notify(this.readableError(error), true);
        } finally {
            this.loading = false;
        }
    }

    destroy() {
        this.unsubscribeController?.();
        this.unsubscribePage?.();
        for (const unsubscribe of this.unsubscribeUpdates) unsubscribe();
        if (this.toastTimer) clearTimeout(this.toastTimer);
    }

    text(key: string, values?: Record<string, string | number>) {
        return t(key, values);
    }

    language(code: string) {
        return languageName(code, this.resolvedLocale);
    }

    routeName(routeId?: string) {
        return this.text(routeId === 'microphone' ? 'microphone' : 'systemAudio');
    }

    async setView(view: MainView) {
        this.view = view;
        if (view === 'history') await this.history.load();
    }

    async startTranslation() {
        await sendControllerAction({ type: 'translation', command: 'start' });
    }

    async togglePause() {
        const command = this.translationState === 'paused' ? 'resume' : 'pause';
        await sendControllerAction({ type: 'translation', command });
    }

    async stopTranslation() {
        await sendControllerAction({ type: 'translation', command: 'stop' });
    }

    async toggleOverlay() {
        await sendControllerAction({ type: 'toggleOverlay' });
    }

    updateLocale(value: AppConfig['locale']) {
        this.config.locale = value;
        setLocale(value);
        document.documentElement.lang = this.resolvedLocale;
        this.dispatch({ type: 'locale', locale: value });
    }

    async updateAutostart(enabled: boolean) {
        if (this.autostartLoading) return;
        const previous = this.autostartStatus;
        this.autostartStatus = enabled ? 'enabled' : 'disabled';
        this.autostartLoading = true;
        try {
            this.autostartStatus = await setAutostartEnabled(enabled);
        } catch (error) {
            this.autostartStatus = previous;
            this.notify(this.readableError(error), true);
        } finally {
            this.autostartLoading = false;
        }
    }

    // The backend owns the whole update state; this only mirrors what it announces. A
    // failure here leaves the footer on its version line rather than blocking startup.
    private async watchUpdates() {
        try {
            this.unsubscribeUpdates = await Promise.all([
                onUpdateStatus((status: UpdateStatus) => {
                    this.update = status;
                }),
                onUpdateFocus(() => {
                    void this.setView('general');
                }),
            ]);
            this.update = await getUpdateStatus();
        } catch {
            // Updates simply stay unknown.
        }
    }

    async checkForUpdates() {
        try {
            await checkForUpdates();
        } catch (error) {
            this.notify(this.readableError(error), true);
        }
    }

    async updateAutoCheck(enabled: boolean) {
        const previous = this.update.autoCheck;
        this.update = { ...this.update, autoCheck: enabled };
        try {
            await setAutoCheckUpdates(enabled);
        } catch (error) {
            this.update = { ...this.update, autoCheck: previous };
            this.notify(this.readableError(error), true);
        }
    }

    async downloadUpdate() {
        try {
            await downloadUpdate();
        } catch (error) {
            this.notify(this.readableError(error), true);
        }
    }

    // Replaces the app and relaunches it, so nothing after this runs on success.
    async installUpdate() {
        try {
            await installUpdate();
        } catch (error) {
            this.notify(this.readableError(error), true);
        }
    }

    // The opener allowlist is `<repository>/*`, and a glob's `/` is literal: the bare
    // repository address is only reachable with the slash.
    async openUpdatePage(path = '/') {
        try {
            await openExternal(`${REPOSITORY_URL}${path}`);
        } catch (error) {
            this.notify(this.readableError(error), true);
        }
    }

    async openAutostartSettings() {
        try {
            await openAutostartSettings();
        } catch (error) {
            this.notify(this.readableError(error), true);
        }
    }

    updateQwen<Field extends keyof AppConfig['qwen']>(
        field: Field,
        value: AppConfig['qwen'][Field],
    ) {
        if (this.translationActive) return false;
        this.config.qwen[field] = value;
        this.dispatch({ type: 'qwenSettings', patch: { ...this.config.qwen } });
        return true;
    }

    refreshAssets() {
        this.dispatch({ type: 'refreshAssets' });
    }

    /** Downloads what a language's pack still lacks. */
    downloadPack(engine: string, language: string, needs: PackPart[]) {
        for (const part of needs) {
            this.dispatch(part === 'recognition'
                ? { type: 'installAsset', engine, language }
                // The system's sheet, the only way to a translation language. The window
                // around it is the engine's, so the interface words it.
                : {
                    type: 'downloadTranslation',
                    engine,
                    language,
                    prompt: this.text('translationDownloadPrompt', { language: this.language(language) }),
                });
        }
    }

    private removeAsset(engine: string, language: string) {
        this.dispatch({ type: 'removeAsset', engine, language });
    }

    /**
     * Removes what the app holds of a pack. Its translation is the system's, which only
     * the user can remove there, so the pack stays whole until that is gone: someone who
     * changes their mind in System Settings keeps a pack that works.
     */
    removePack(engine: string, language: string) {
        const status = this.assets[engine]?.status;
        if (status && translated(status, language)) this.leaving.add(`${engine} ${language}`);
        else this.removeAsset(engine, language);
    }

    private finishRemovals() {
        if (this.translationActive) return;
        for (const pack of this.leaving) {
            const [engine, language] = pack.split(' ');
            const status = this.assets[engine]?.status;
            if (!status || translated(status, language)) continue;
            this.leaving.delete(pack);
            if (status.reserved.includes(language)) this.removeAsset(engine, language);
        }
    }

    cancelAsset(engine: string, language: string) {
        this.dispatch({ type: 'cancelAsset', engine, language });
    }

    async saveCredential(provider: string, secret: string) {
        if (this.translationActive || !secret) return false;
        try {
            this.credentials = await invoke('set_provider_credential', {
                provider,
                secret,
            });
            return true;
        } catch (error) {
            this.notify(this.readableError(error), true);
            return false;
        }
    }

    async clearCredential(provider: string) {
        if (this.translationActive) return false;
        try {
            this.credentials = await invoke('set_provider_credential', {
                provider,
                secret: '',
            });
            return true;
        } catch (error) {
            this.notify(this.readableError(error), true);
            return false;
        }
    }

    async testConnection(provider: string): Promise<ConnectionVerdict> {
        try {
            return await invoke('test_connection', { provider });
        } catch {
            return 'failed';
        }
    }

    /** Emptied only now, so the same message is announced again next time. */
    toastFaded() {
        if (!this.toastVisible) this.toastMessage = '';
    }

    notify(message: string, error = false) {
        if (!message) return;
        if (this.toastTimer) clearTimeout(this.toastTimer);
        this.toastMessage = message;
        this.toastIsError = error;
        this.toastVisible = true;
        this.toastTimer = setTimeout(() => {
            this.toastVisible = false;
        }, 3200);
    }

    private applyControllerSnapshot(snapshot: ControllerSnapshot) {
        this.translationState = snapshot.translationState;
        this.overlayVisible = snapshot.overlayVisible;
        this.config.overlay = structuredClone(snapshot.config);
        this.config.audio = structuredClone(snapshot.audio);
        this.config.locale = snapshot.preferredLocale;
        this.config.qwen = structuredClone(snapshot.qwen);
        // Per key, so a snapshot that changes nothing here wakes nothing that reads it.
        for (const [id, ready] of Object.entries(snapshot.readyEngines)) this.readyEngines[id] = ready;
        // Every snapshot carries the assets and few change them.
        const assets = JSON.stringify(snapshot.assets);
        if (assets !== this.assetsSeen) {
            this.assetsSeen = assets;
            this.assets = snapshot.assets;
        }
        this.finishRemovals();
        for (const routeId of ROUTE_IDS) {
            const route = snapshot.routes[routeId];
            this.config.routes[routeId] = structuredClone(route.config);
            this.routeStates[routeId] = { state: route.state, error: route.error };
            this.turns[routeId] = route.turns.map(turn => ({ ...turn }));
            this.drafts[routeId] = { ...route.draft };
        }
        setLocale(snapshot.locale);
        const block = snapshot.startBlock;
        // The window was opened for this one; a refusal that is the panel's stays there.
        if (block?.place === 'translators' && block.attempt !== this.lastRefusal) {
            this.lastRefusal = block.attempt;
            this.view = 'services';
            this.notify(this.text(block.code), true);
        }
        const notice = snapshot.notice;
        if (notice && notice.id !== this.lastNoticeId) {
            this.lastNoticeId = notice.id;
            this.notify(this.readableError(notice.message), true);
        }
    }

    private dispatch(action: Parameters<typeof sendControllerAction>[0]) {
        void sendControllerAction(action)
            .catch(error => this.notify(this.readableError(error), true));
    }

    private readableError(error: unknown) {
        return readableRuntimeError(error, (key: string) => this.text(key));
    }
}
