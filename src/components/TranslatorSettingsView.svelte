<script lang="ts">
    import type { AppState } from '../app/state.svelte';
    import { docsUrl, keyPlaceholder, providers } from '../core/translators.js';
    import { openExternal } from '../core/runtime.js';
    import Icon from './Icon.svelte';
    import SavedField from './SavedField.svelte';

    let { state: app }: { state: AppState } = $props();
    const providerOptions: string[] = providers();
    let selectedProvider = $state(providerOptions[0]);

    const keyLabel = $derived(`${app.text(selectedProvider)} API Key`);

    const text = (key: string) => app.text(key);
    const mark = (provider: string) => provider.charAt(0).toUpperCase();

    async function confirmClear(name: string, clear: () => boolean | Promise<boolean>) {
        const confirmed = await app.confirm.ask({
            title: app.text('confirmClear', { name }),
            detail: app.text('confirmClearDetail', { provider: app.text(selectedProvider) }),
            confirmLabel: app.text('clear'),
        });
        return confirmed && clear();
    }

    function help(topic: string) {
        const url = docsUrl(selectedProvider, topic, app.resolvedLocale);
        if (url) openExternal(url);
    }
</script>

<div class="preference-view translator-view">
    <header class="page-heading">
        <h1>{app.text('translators')}</h1>
    </header>

    <section class="translator-workspace">
        <aside class="translator-sidebar">
            <nav aria-label={app.text('translatorList')}>
                {#each providerOptions as provider}
                    <button
                        class:active={selectedProvider === provider}
                        aria-current={selectedProvider === provider ? 'page' : undefined}
                        onclick={() => selectedProvider = provider}
                    >
                        <span class="provider-mark" class:qwen={provider === 'qwen'}>{mark(provider)}</span>
                        <span>
                            <strong>{app.text(provider)}</strong>
                            <small class:ready={app.readyEngines[provider]}>
                                <i></i>{app.text(app.readyEngines[provider] ? 'configured' : 'notConfigured')}
                            </small>
                        </span>
                        <span class="provider-chevron">›</span>
                    </button>
                {/each}
            </nav>
        </aside>

        <div class="translator-detail">
            <header class="provider-heading">
                <span class="provider-mark large" class:qwen={selectedProvider === 'qwen'}>{mark(selectedProvider)}</span>
                <div>
                    <h2>{app.text(selectedProvider)}</h2>
                    <p>{app.text(`${selectedProvider}Description`)}</p>
                    {#if docsUrl(selectedProvider, 'languages', app.resolvedLocale)}
                        <button class="doc-link" onclick={() => help('languages')}>
                            {app.text('supportedLanguages')}<Icon name="external" size={11} />
                        </button>
                    {/if}
                </div>
            </header>

            <section class="provider-form">
                {#if selectedProvider === 'qwen'}
                    <label class="provider-row">
                        <span><strong>{app.text('qwenRegion')}</strong></span>
                        <select
                            value={app.config.qwen.region}
                            disabled={app.translationActive}
                            onchange={(event) => app.updateQwen('region', event.currentTarget.value as typeof app.config.qwen.region)}
                        >
                            <option value="beijing">{app.text('beijing')}</option>
                            <option value="singapore">{app.text('singapore')}</option>
                        </select>
                    </label>
                    <div class="provider-row">
                        <span>
                            <strong>{app.text('workspaceId')}</strong>
                            <button class="doc-link" onclick={() => help('workspaceId')}>
                                {app.text('whereToFind')}<Icon name="external" size={11} />
                            </button>
                        </span>
                        <SavedField
                            saved={app.config.qwen.workspaceId}
                            placeholder="llm-…"
                            label={app.text('workspaceId')}
                            disabled={app.translationActive}
                            {text}
                            onsave={(value) => app.updateQwen('workspaceId', value)}
                            onclear={() => confirmClear(app.text('workspaceId'), () => app.updateQwen('workspaceId', ''))}
                        />
                    </div>
                {/if}

                <div class="provider-row">
                    <span>
                        <strong>API Key</strong>
                        <button class="doc-link" onclick={() => help('apiKey')}>
                            {app.text('getApiKey')}<Icon name="external" size={11} />
                        </button>
                    </span>
                    {#key selectedProvider}
                        <SavedField
                            saved={app.credentials[selectedProvider] ?? ''}
                            secret
                            placeholder={keyPlaceholder(selectedProvider)}
                            label={keyLabel}
                            disabled={app.translationActive}
                            {text}
                            onsave={(value) => app.saveCredential(selectedProvider, value)}
                            onclear={() => confirmClear(keyLabel, () => app.clearCredential(selectedProvider))}
                        />
                    {/key}
                </div>
            </section>
        </div>
    </section>
</div>
