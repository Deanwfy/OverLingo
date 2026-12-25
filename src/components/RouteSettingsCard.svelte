<script lang="ts">
    import { whole } from '../app/packs';
    import {
        routeIcon,
        type ControllerSnapshot,
        type OverlayAction,
        type RouteConfig,
        type RouteId,
    } from '../app/types';
    import { t } from '../core/locale.svelte';
    import { LANGUAGES, languageList, languageName } from '../core/languages.js';
    import { accepts, supportsPair, translator, translators } from '../core/translators.js';
    import Icon from './Icon.svelte';

    let { routeId, state, send, starting, enabledCount, onPacks }: {
        routeId: RouteId;
        state: ControllerSnapshot;
        send: (action: OverlayAction) => void;
        starting: boolean;
        enabledCount: number;
        /** To the services page, for an engine's language packs and the ones wanted. */
        onPacks: (engine: string, languages: string[]) => void;
    } = $props();

    let route = $derived(state.routes[routeId].config);
    let selectedApplication = $derived(state.audio.system.application);
    let selectedMicrophone = $derived(state.audio.microphone.device);

    let ready = $derived(
        translators().filter(entry => state.readyEngines[entry.provider]),
    );
    let engineId = $derived(translator(route.model)?.provider ?? '');
    // A translator that stopped being ready behind the app's back (a key that went missing,
    // an unreadable keychain) is shown as none yet; the stored choice comes back with it.
    let selectedModel = $derived(state.readyEngines[engineId] ? route.model : '');

    // What a refused start points at in this card.
    let blockedBy = $derived(
        state.startBlock?.place === 'route' && (state.startBlock.id ?? routeId) === routeId
            ? state.startBlock.code
            : null,
    );

    // Where the translator downloads its languages: what it has, and what this route lacks.
    // Downloading is the services page's; the card only uses what is there.
    let packs = $derived(state.assets[engineId]?.status);
    let lacking = $derived(state.routes[routeId].needs);
    // The option that leads to the rest of the languages, not a language itself.
    const MORE = '+';

    // The end the translator cannot take; both when each is fine and it is the pair.
    function languageBlocked(field: 'source' | 'target') {
        if (blockedBy === 'languagePackMissing') {
            return lacking.includes(route[`${field}Language`]);
        }
        if (blockedBy !== 'invalidLanguagePair' && blockedBy !== 'unsupportedLanguage') return false;
        const taken = (end: 'source' | 'target') => accepts(route.model, end, route[`${end}Language`]);
        return !taken(field) || taken(field === 'source' ? 'target' : 'source');
    }

    // Being set up is not part of the route, so hiding a translator that is not costs no
    // reachability — the user sets it up first either way. Lacking the route's languages
    // is a relation between route fields, so those stay selectable and merely say so;
    // forbidding them would strand any pair the current translator cannot serve.
    function translatorOptions(route: RouteConfig) {
        return ready.map(entry => ({
            id: entry.id,
            provider: entry.provider,
            name: entry.name
                + (supportsPair(entry.id, route.sourceLanguage, route.targetLanguage)
                    ? ''
                    : ` · ${t('unsupportedLanguages')}`),
        }));
    }

    // Under the name the provider's page in the main window carries, so the key set up
    // there and the models it brings read as one thing.
    function translatorGroups(route: RouteConfig) {
        const options = translatorOptions(route);
        return [...new Set(options.map(entry => entry.provider))].map(provider => ({
            provider,
            entries: options.filter(entry => entry.provider === provider),
        }));
    }

    // Filtered to what the translator accepts, except for the value the route already
    // holds: switching translator must not blank the select, and seeing the offending
    // language is how the user knows what to fix. Reachability is preserved by the
    // translator picker, which is never restricted — switch first, then fix the language.
    function languageOptions(route: RouteConfig, field: 'source' | 'target') {
        const current = field === 'source' ? route.sourceLanguage : route.targetLanguage;
        // Where the translator downloads its languages, only those all there are offered.
        const there = (code: string) => !packs || whole(packs, code);
        return LANGUAGES
            .map(code => ({ code, accepted: accepts(route.model, field, code) }))
            .filter(({ code, accepted }) => (accepted && there(code)) || code === current)
            .map(({ code, accepted }) => ({ code, accepted, name: languageName(code, state.locale) }))
            .sort((left, right) => left.name.localeCompare(right.name, state.locale))
            .map(({ code, accepted, name }) => !accepted
                ? { code, name: `${name} · ${t('unsupportedByModel')}` }
                : there(code)
                    ? { code, name }
                    : { code, name: `${name} · ${t('notDownloaded')}` });
    }

    function patchRoute(patch: Partial<RouteConfig>) {
        send({ type: 'routeSettings', routeId, patch });
    }

    function toggleRoute() {
        const enabled = state.routes[routeId].config.enabled !== false;
        if (starting || (enabled && enabledCount === 1)) return;
        send({ type: 'route', routeId, enabled: !enabled });
    }

    function updateLanguage(field: 'sourceLanguage' | 'targetLanguage', select: HTMLSelectElement) {
        const route = state.routes[routeId].config;
        const value = select.value;
        if (value === MORE) {
            select.value = route[field];
            onPacks(engineId, []);
            return;
        }
        const other = field === 'sourceLanguage' ? 'targetLanguage' : 'sourceLanguage';
        patchRoute(
            value === route[other] ? { [field]: value, [other]: route[field] } : { [field]: value },
        );
    }

    function swapLanguages(event: MouseEvent) {
        // Each swap turns the icon another half turn.
        const button = event.currentTarget as HTMLElement;
        button.style.setProperty('--turns', String(Number(button.style.getPropertyValue('--turns')) + 1));
        const route = state.routes[routeId].config;
        patchRoute({
            sourceLanguage: route.targetLanguage,
            targetLanguage: route.sourceLanguage,
        });
    }

    // The language pair is what the user actually asked for, so switching translator never
    // rewrites it. An unsupported combination is left visible until the user resolves it.
    function updateTranslator(model: string) {
        if (model !== state.routes[routeId].config.model) patchRoute({ model });
    }
</script>

<section
    class="route-card"
    class:disabled={!route.enabled}
    data-route={routeId}
>
    <header>
        <span>
            <Icon name={routeIcon(routeId)} size={15} />
            {t(routeId === 'system' ? 'systemAudio' : 'microphone')}
        </span>
        <label class="switch">
            <input
                type="checkbox"
                checked={route.enabled}
                disabled={starting || (route.enabled && enabledCount === 1)}
                aria-label={t(routeId === 'system' ? 'systemAudio' : 'microphone')}
                aria-invalid={blockedBy === 'chooseAudioSource' || undefined}
                onchange={toggleRoute}
            />
            <i></i>
        </label>
    </header>

    {#if routeId === 'system'}
        <label class="field">
            <span>{t('audioFrom')}</span>
            <select
                value={state.audio.system.scope === 'application' ? selectedApplication?.bundleId : 'all'}
                disabled={!route.enabled || state.capture.loading || starting
                    || !state.capture.capabilities.applicationCapture}
                onchange={(event) => send({ type: 'capture', bundleId: event.currentTarget.value })}
            >
                <option value="all">{t('allComputerAudio')}</option>
                {#if state.audio.system.scope === 'application' && selectedApplication && !state.capture.applications.some(app => app.bundleId === selectedApplication.bundleId)}
                    <option value={selectedApplication.bundleId}>{selectedApplication.name} · {t('unavailable')}</option>
                {/if}
                {#each state.capture.applications as application}
                    <option value={application.bundleId}>{application.name}</option>
                {/each}
            </select>
        </label>
    {/if}

    {#if routeId === 'microphone'}
        <label class="field">
            <span>{t('microphoneFrom')}</span>
            <select
                value={selectedMicrophone ?? 'default'}
                disabled={!route.enabled || state.capture.loading || starting}
                onchange={(event) => send({ type: 'microphoneDevice', device: event.currentTarget.value })}
            >
                <option value="default">{t('defaultMicrophone')}</option>
                {#if selectedMicrophone && !state.capture.microphones.includes(selectedMicrophone)}
                    <option value={selectedMicrophone}>{selectedMicrophone} · {t('unavailable')}</option>
                {/if}
                {#each state.capture.microphones as microphone}
                    <option value={microphone}>{microphone}</option>
                {/each}
            </select>
        </label>
    {/if}

    {#snippet morePacks()}
        {#if packs}
            <hr />
            <option value={MORE}>{t('moreLanguages')}</option>
        {/if}
    {/snippet}

    <div class="language-pair">
        <label class="field">
            <span>{t('sourceLanguage')}</span>
            <select
                value={route.sourceLanguage}
                aria-invalid={languageBlocked('source') || undefined}
                disabled={!route.enabled || starting}
                onchange={(event) => updateLanguage('sourceLanguage', event.currentTarget)}
            >
                {#each languageOptions(route, 'source') as language}
                    <option value={language.code}>{language.name}</option>
                {/each}
                {@render morePacks()}
            </select>
        </label>
        <button
            class="swap"
            disabled={!route.enabled || starting}
            title={t('swapLanguages')}
            aria-label={t('swapLanguages')}
            onclick={swapLanguages}
        ><Icon name="swap" size={15} /></button>
        <label class="field">
            <span>{t('targetLanguage')}</span>
            <select
                value={route.targetLanguage}
                aria-invalid={languageBlocked('target') || undefined}
                disabled={!route.enabled || starting}
                onchange={(event) => updateLanguage('targetLanguage', event.currentTarget)}
            >
                {#each languageOptions(route, 'target') as language}
                    <option value={language.code}>{language.name}</option>
                {/each}
                {@render morePacks()}
            </select>
        </label>
    </div>

    {#if lacking.length}
        <p class="route-need" class:refused={blockedBy === 'languagePackMissing'}>
            <span>{languageList(lacking, state.locale)} · {t('notDownloaded')}</span>
            <button disabled={starting} onclick={() => onPacks(engineId, lacking)}>
                {t('goDownload')}<Icon name="chevron" size={12} />
            </button>
        </p>
    {/if}

    <label class="field">
        <span>{t('model')}</span>
        <select
            value={selectedModel}
            aria-invalid={blockedBy === 'chooseTranslator' || undefined}
            disabled={!route.enabled || starting || !ready.length}
            onchange={(event) => updateTranslator(event.currentTarget.value)}
        >
            {#if !selectedModel}
                <option value="" disabled>{t(ready.length ? 'chooseTranslator' : 'noTranslator')}</option>
            {/if}
            {#each translatorGroups(route) as { provider, entries }}
                <optgroup label={t(provider)}>
                    {#each entries as entry}
                        <option value={entry.id}>{entry.name}</option>
                    {/each}
                </optgroup>
            {/each}
        </select>
    </label>
</section>
