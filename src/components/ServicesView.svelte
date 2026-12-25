<script lang="ts">
    import { untrack } from 'svelte';
    import type { AppState } from '../app/state.svelte';
    import type { ConnectionVerdict } from '../app/types';
    import { docsUrl, engine, keyPlaceholder, providers } from '../core/translators.js';
    import { openExternal } from '../core/runtime.js';
    import Icon from './Icon.svelte';
    import LanguagePacks from './LanguagePacks.svelte';
    import ProviderMark from './ProviderMark.svelte';
    import SavedField from './SavedField.svelte';

    let { state: app }: { state: AppState } = $props();
    // An on-device service is listed only where it can run, which the backend says by
    // reporting on its assets, and the engine by what it finds.
    const runs = (id: string) => app.assets[id] && app.assets[id].status?.available !== false;
    const groups = $derived([
        { title: 'onDevice', providers: (providers('device') as string[]).filter(runs) },
        { title: 'cloud', providers: providers('cloud') as string[] },
    ].filter(group => group.providers.length));
    const firstKeyed: string = providers('cloud')[0];
    let selectedProvider = $state(untrack(() => groups[0].providers[0]));
    const keyed = $derived(engine(selectedProvider)?.key ?? true);

    // Sent here for an engine's language packs: its page is shown. Only when asked, so
    // a service chosen since is not taken away by the next report on the assets.
    $effect(() => {
        const wanted = app.packsWanted?.engine;
        if (wanted && untrack(() => groups).some(group => group.providers.includes(wanted))) {
            selectedProvider = wanted;
        }
    });
    $effect(() => () => {
        app.packsWanted = null;
    });

    // What is installed can change behind the app, in System Settings for one.
    $effect(() => {
        const refresh = () => app.refreshAssets();
        refresh();
        window.addEventListener('focus', refresh);
        return () => window.removeEventListener('focus', refresh);
    });

    const keyLabel = $derived(`${app.text(selectedProvider)} API Key`);
    // Opened with nothing able to translate, the page is waiting for a key: the cursor
    // starts in its field. Read once, so choosing another service does not move focus.
    const awaitingKey = untrack(() => !Object.values(app.readyEngines).some(Boolean));

    const text = (key: string) => app.text(key);

    // What the last test of each service came to. Kept on the page only, and dropped as
    // soon as what was tested is no longer what is stored.
    let verdicts = $state<Record<string, ConnectionVerdict | 'testing'>>({});
    const verdict = $derived(verdicts[selectedProvider]);

    /** For whatever changes what a service is reached with. */
    async function changing(change: boolean | Promise<boolean>) {
        const provider = selectedProvider;
        const changed = await change;
        if (changed) delete verdicts[provider];
        return changed;
    }

    async function test() {
        const provider = selectedProvider;
        verdicts[provider] = 'testing';
        const result = await app.testConnection(provider);
        // Unless what was being tested changed under it.
        if (verdicts[provider] === 'testing') verdicts[provider] = result;
    }

    async function confirmClear(name: string, clear: () => boolean | Promise<boolean>) {
        const confirmed = await app.confirm.ask({
            title: app.text('confirmClear', { name }),
            detail: app.text('confirmClearDetail', { provider: app.text(selectedProvider) }),
            confirmLabel: app.text('clear'),
        });
        return confirmed && clear();
    }

</script>

{#snippet docLink(topic: string, label: string)}
    {@const url = docsUrl(selectedProvider, topic, app.resolvedLocale)}
    {#if url}
        <button class="doc-link" onclick={() => openExternal(url)}>
            {app.text(label)}<Icon name="external" size={12} />
        </button>
    {/if}
{/snippet}

<div class="page services-view">
    <h1 class="visually-hidden">{app.text('services')}</h1>
    <nav class="service-list" aria-label={app.text('serviceList')}>
        {#each groups as group}
            <h2 class="group-title">{app.text(group.title)}</h2>
            <div>
                {#each group.providers as provider}
                    <button
                        aria-current={selectedProvider === provider ? 'page' : undefined}
                        onclick={() => selectedProvider = provider}
                    >
                        <ProviderMark {provider} />
                        <span>
                            <strong>{app.text(provider)}</strong>
                            {#if app.readyEngines[provider]}<small>{app.text('ready')}</small>{/if}
                        </span>
                    </button>
                {/each}
            </div>
        {/each}
    </nav>

    <section class="panel service-detail">
        <header class="service-heading">
            <ProviderMark provider={selectedProvider} large />
            <div>
                <div class="service-title">
                    <h2>{app.text(selectedProvider)}</h2>
                    <span class="tag">{app.text(engine(selectedProvider)?.runs === 'device' ? 'onDevice' : 'cloud')}</span>
                </div>
                <p>{app.text(`${selectedProvider}Description`)}</p>
            </div>
            {#if app.credentials[selectedProvider]}
                <div class="connection-test" aria-live="polite">
                    {#if verdict === 'ok'}
                        <span class="ticked"><Icon name="check" size={14} />{app.text('connectionOk')}</span>
                    {:else if verdict === 'keyRejected' || verdict === 'failed'}
                        <span class="refused">
                            <Icon name="alert" size={14} />{app.text(verdict === 'failed' ? 'connectionFailed' : 'keyRejected')}
                        </span>
                    {/if}
                    <button class="button" disabled={verdict === 'testing' || app.translationActive} onclick={test}>
                        {#if verdict === 'testing'}
                            <span class="glyph spinning"><Icon name="spinner" size={14} /></span>{app.text('testingConnection')}
                        {:else}
                            {app.text('testConnection')}
                        {/if}
                    </button>
                </div>
            {/if}
        </header>

        {#if app.assets[selectedProvider]}
            <LanguagePacks state={app} engine={selectedProvider} />
        {/if}
        {#if keyed}
        <h3 class="group-title">{app.text('connection')}</h3>
        <div class="rows">
            {#if selectedProvider === 'qwen'}
                <label class="row">
                    <span class="row-label"><strong>{app.text('qwenRegion')}</strong></span>
                    <select
                        value={app.config.qwen.region}
                        disabled={app.translationActive}
                        onchange={(event) => changing(app.updateQwen('region', event.currentTarget.value as typeof app.config.qwen.region))}
                    >
                        <option value="beijing">{app.text('beijing')}</option>
                        <option value="singapore">{app.text('singapore')}</option>
                    </select>
                </label>
                <div class="row">
                    <span class="row-label">
                        <strong>{app.text('workspaceId')}</strong>
                        {@render docLink('workspaceId', 'whereToFind')}
                    </span>
                    <SavedField
                        saved={app.config.qwen.workspaceId}
                        placeholder="llm-…"
                        label={app.text('workspaceId')}
                        disabled={app.translationActive}
                        {text}
                        onsave={(value) => changing(app.updateQwen('workspaceId', value))}
                        onclear={() => changing(confirmClear(app.text('workspaceId'), () => app.updateQwen('workspaceId', '')))}
                    />
                </div>
            {/if}

            <div class="row">
                <span class="row-label"><strong>API Key</strong></span>
                {#key selectedProvider}
                    <SavedField
                        saved={app.credentials[selectedProvider] ?? ''}
                        secret
                        primary
                        focused={awaitingKey && selectedProvider === firstKeyed}
                        placeholder={keyPlaceholder(selectedProvider)}
                        label={keyLabel}
                        disabled={app.translationActive}
                        {text}
                        onsave={(value) => changing(app.saveCredential(selectedProvider, value))}
                        onclear={() => changing(confirmClear(keyLabel, () => app.clearCredential(selectedProvider)))}
                    />
                {/key}
            </div>
        </div>

        <div class="service-links">
            {@render docLink('apiKey', 'getApiKey')}
            {@render docLink('languages', 'supportedLanguages')}
        </div>
        {/if}
    </section>
</div>
