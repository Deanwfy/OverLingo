<script lang="ts">
    import { untrack } from 'svelte';
    import { fade } from 'svelte/transition';
    import { reducedMotion } from '../app/glide';
    import { arriving, held, packNeeds, sheetOnly, translated } from '../app/packs';
    import type { AppState } from '../app/state.svelte';
    import { openExternal } from '../core/runtime.js';
    import { docsUrl, engineLanguages } from '../core/translators.js';
    import Icon from './Icon.svelte';

    let { state: app, engine }: { state: AppState; engine: string } = $props();

    let explained = $state(false);
    const assets = $derived(app.assets[engine]);
    const status = $derived(assets?.status);
    const settings = $derived(docsUrl(engine, 'translationLanguages', app.resolvedLocale));

    // What the engine's models hear.
    const heard = $derived(engineLanguages(engine, 'source') as string[]);

    // What was installed when the table was first drawn comes first, and stays where it
    // is while the page is open: a row never moves under the pointer that installed it.
    let first = $state<Set<string> | null>(null);
    $effect(() => {
        if (!status || untrack(() => first)) return;
        first = new Set(heard.filter(code => status.recognition[code] === 'installed' || translated(status, code)));
    });

    // The languages a route asked for and lacks: marked, and brought into view once.
    const wanted = $derived(app.packsWanted?.engine === engine ? app.packsWanted.languages : []);
    const listed = $derived(Boolean(status));
    let list = $state<HTMLElement>();
    $effect(() => {
        if (wanted.length && listed) list?.querySelector('.wanted')?.scrollIntoView({ block: 'center' });
    });

    const rows = $derived.by(() => {
        if (!status) return [];
        const locale = app.resolvedLocale;
        return heard
            .filter(code => (status.recognition[code] ?? 'unsupported') !== 'unsupported')
            .map(code => {
                const needs = packNeeds(status, code);
                const progress = assets?.installing[code];
                const state = progress !== undefined ? 'installing'
                    : assets?.removing.includes(code) ? 'removing'
                    : arriving(assets, code, needs) ? 'arriving'
                    : needs.join('+') || 'downloaded';
                return {
                    code,
                    name: app.language(code),
                    needs,
                    progress,
                    state,
                    // Which half is on its way, while one is.
                    stage: state === 'installing' ? 'recognition' : state === 'arriving' ? 'translation' : null,
                    // Until its download starts.
                    wanted: wanted.includes(code) && needs.length > 0 && progress === undefined
                        && !arriving(assets, code, needs),
                    // Only what this app holds is its to remove; the rest is the system's.
                    held: held(status, code),
                    // The system's translation language, removed in System Settings. A
                    // recognition asset the system keeps for itself is removed nowhere.
                    outside: translated(status, code),
                };
            })
            .sort((left, right) => Number(first?.has(right.code) ?? false) - Number(first?.has(left.code) ?? false)
                || left.name.localeCompare(right.name, locale));
    });

    // One press for the whole pack. What only the system holds is removed in System
    // Settings, which no app can do for the user; what this app holds follows by itself.
    async function remove(row: (typeof rows)[number]) {
        const direct = row.held && !row.outside;
        const confirmed = await app.confirm.ask({
            title: app.text('confirmRemovePack', { language: row.name }),
            detail: app.text('removePackDetail'),
            confirmLabel: app.text(direct ? 'remove' : 'openSystemSettings'),
            plain: !direct,
        });
        if (!confirmed) return;
        if (row.held) app.removePack(engine, row.code);
        if (row.outside && settings) openExternal(settings);
    }
</script>

{#snippet stop(label: string, press: () => void)}
    <button class="icon-button ghost" aria-label={app.text(label)} title={app.text(label)} onclick={press}>
        <Icon name="close" size={15} />
    </button>
{/snippet}

{#if status}
    <div class="pack-heading">
        <h3 class="group-title">{app.text('languagePacks')}</h3>
        <button
            aria-expanded={explained}
            aria-controls="language-packs-note"
            aria-label={app.text('languagePacksAbout')}
            title={app.text('languagePacksAbout')}
            onclick={() => explained = !explained}
        ><Icon name="help" size={14} /></button>
    </div>
    {#if explained}
        <p id="language-packs-note" class="pack-note appearing">{app.text('languagePacksNote')}</p>
    {/if}
    {#if !app.readyEngines[engine]}
        <p class="pack-note">{app.text('languagePacksNeedTwo')}</p>
    {/if}
    <ul class="rows language-packs" bind:this={list}>
        {#each rows as row (row.code)}
            <li class="row" class:wanted={row.wanted}>
                <span class="row-label"><strong>{row.name}</strong></span>
                <!-- What has become of the pack fades in as it changes. The two halves of a
                     download are one stretch: only the words change, one fading into the other. -->
                {#key row.stage ? 'downloading' : row.state}
                    <span class="pack-state appearing">
                        {#if row.stage}
                            <span class="pack-stage">
                                {#key row.stage}
                                    <small transition:fade={{ duration: reducedMotion() ? 0 : 140 }}>{app.text(`${row.stage}Model`)}</small>
                                {/key}
                            </span>
                            <!-- Before the bar, away from where 「download」 was just pressed. The
                                 system's own download is stopped where the system keeps it. -->
                            {#if row.stage === 'recognition'}
                                {@render stop('cancelDownload', () => app.cancelAsset(engine, row.code))}
                                <progress value={row.progress} aria-label={app.text('downloading')}></progress>
                            {:else}
                                {#if settings}{@render stop('cancelInSettings', () => openExternal(settings))}{/if}
                                <progress aria-label={app.text('downloading')}></progress>
                            {/if}
                        {:else if row.state === 'removing'}
                            <small><span class="glyph spinning"><Icon name="spinner" size={13} /></span>{app.text('removing')}</small>
                        {:else}
                            {#if row.held || (row.outside && settings)}
                                <button class="button danger" disabled={row.held && app.translationActive} onclick={() => remove(row)}>
                                    {app.text('remove')}
                                </button>
                            {/if}
                            {#if row.state === 'downloaded'}
                                <small class="ticked"><Icon name="check" size={13} />{app.text('downloaded')}</small>
                            {:else}
                                <button
                                    class="button"
                                    disabled={sheetOnly(row.needs) && assets?.downloading}
                                    onclick={() => app.downloadPack(engine, row.code, row.needs)}
                                >{app.text(row.held || row.outside ? 'continueDownload' : 'download')}</button>
                            {/if}
                        {/if}
                    </span>
                {/key}
            </li>
        {/each}
    </ul>
{/if}
