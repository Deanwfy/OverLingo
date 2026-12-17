<script lang="ts">
    import type { AppState } from '../app/state.svelte';
    import type { SessionExportMode, SessionSummary } from '../app/types';
    import { formatDate, formatDuration } from '../app/format';
    import Icon from './Icon.svelte';

    const EXPORT_MODES: Array<{ mode: SessionExportMode; label: string }> = [
        { mode: 'source', label: 'exportSource' },
        { mode: 'target', label: 'exportTarget' },
        { mode: 'both', label: 'exportBoth' },
    ];

    let { state: app }: { state: AppState } = $props();
    let exportOpen = $state(false);
    let renaming = $state(false);
    let draftTitle = $state('');
    let selecting = $state(false);
    let checked = $state.raw<string[]>([]);
    // What is ticked and still listed: a session can leave the list from the detail pane.
    const picked = $derived.by(() => {
        const listed = new Set(app.history.items.map(session => session.id));
        return checked.filter(id => listed.has(id));
    });
    const allPicked = $derived(picked.length === app.history.items.length);

    $effect(() => {
        void app.history.selected?.id;
        exportOpen = false;
        renaming = false;
    });

    function startRename() {
        draftTitle = app.history.selected?.title ?? '';
        renaming = true;
    }

    function commitRename() {
        if (!renaming) return;
        renaming = false;
        void app.history.rename(draftTitle);
    }

    function onRenameKey(event: KeyboardEvent) {
        if (event.key === 'Enter') commitRename();
        else if (event.key === 'Escape') renaming = false;
    }

    function exportSession(mode: SessionExportMode) {
        exportOpen = false;
        void app.history.export(mode);
    }

    function stopSelecting() {
        selecting = false;
        checked = [];
    }

    function toggleAll() {
        checked = allPicked ? [] : app.history.items.map(session => session.id);
    }

    async function confirmDelete(ids: string[], title: string) {
        const confirmed = await app.confirm.ask({
            title,
            detail: app.text('deleteIrreversible'),
            confirmLabel: app.text('delete'),
        });
        if (confirmed) await app.history.delete(ids);
        return confirmed;
    }

    async function deletePicked() {
        const title = app.text('confirmDeleteMany', { count: picked.length });
        if (await confirmDelete(picked, title)) stopSelecting();
    }

    function deleteOpen() {
        const open = app.history.selected;
        if (open) void confirmDelete([open.id], app.text('confirmDelete'));
    }

    function focusField(node: HTMLInputElement) {
        node.focus();
        node.select();
    }
</script>

<svelte:document onclick={() => { exportOpen = false; }} />

{#snippet summary(session: SessionSummary)}
    <strong>{session.title}</strong>
    <span>{formatDate(session.created_at)} · {formatDuration(session.duration_sec)}</span>
{/snippet}

<div class="preference-view history-view">
    <header class="page-heading">
        <h1>{app.text('history')}</h1>
    </header>

    <div class="history-layout">
        <aside class="history-sidebar">
            {#if app.history.items.length === 0}
                <div class="history-placeholder">
                    {#if app.history.loading}
                        {app.text('loading')}
                    {:else}
                        <Icon name="history" size={24} />
                        <span>{app.text('noHistory')}</span>
                    {/if}
                </div>
            {:else}
                <header>
                    {#if selecting}
                        <label>
                            <span class="tick">
                                <input
                                    type="checkbox"
                                    aria-label={app.text('selectAll')}
                                    checked={allPicked}
                                    indeterminate={picked.length > 0 && !allPicked}
                                    onchange={toggleAll}
                                />
                                <i></i>
                            </span>
                            {app.text('selectedCount', { count: picked.length })}
                        </label>
                        <div class="history-actions">
                            <button
                                class="icon-button destructive"
                                aria-label={app.text('delete')}
                                disabled={picked.length === 0}
                                onclick={deletePicked}
                            >
                                <Icon name="trash" size={18} />
                            </button>
                            <button class="secondary-button" onclick={stopSelecting}>{app.text('cancel')}</button>
                        </div>
                    {:else}
                        <span>{app.text('sessionCount', { count: app.history.items.length })}</span>
                        <button class="secondary-button" onclick={() => selecting = true}>{app.text('select')}</button>
                    {/if}
                </header>
                <div class="history-list">
                    {#each app.history.items as session (session.id)}
                        {#if selecting}
                            <label class:active={app.history.selected?.id === session.id} class="history-item pickable">
                                <span class="tick">
                                    <input type="checkbox" bind:group={checked} value={session.id} />
                                    <i></i>
                                </span>
                                {@render summary(session)}
                            </label>
                        {:else}
                            <button
                                class:active={app.history.selected?.id === session.id}
                                class="history-item"
                                onclick={() => app.history.select(session)}
                            >
                                {@render summary(session)}
                            </button>
                        {/if}
                    {/each}
                </div>
            {/if}
        </aside>

        <article class="history-detail">
            {#if !app.history.selected}
                <div class="history-placeholder detail-placeholder">{app.text('selectSession')}</div>
            {:else}
                <header>
                    <div class="history-title">
                        {#if renaming}
                            <input
                                use:focusField
                                aria-label={app.text('rename')}
                                bind:value={draftTitle}
                                maxlength="120"
                                onblur={commitRename}
                                onkeydown={onRenameKey}
                            />
                        {:else}
                            <h2>{app.history.selected.title}</h2>
                        {/if}
                        <p>{formatDate(app.history.selected.created_at)} · {formatDuration(app.history.selected.duration_sec)}</p>
                    </div>
                    <div class="history-actions">
                        <div class="menu-anchor">
                            <button
                                class="icon-button"
                                aria-expanded={exportOpen}
                                aria-haspopup="menu"
                                aria-label={app.text('export')}
                                onclick={(event) => { event.stopPropagation(); exportOpen = !exportOpen; }}
                            >
                                <Icon name="export" size={18} />
                            </button>
                            {#if exportOpen}
                                <div class="popup-menu" role="menu">
                                    {#each EXPORT_MODES as option}
                                        <button role="menuitem" onclick={() => exportSession(option.mode)}>
                                            {app.text(option.label)}
                                        </button>
                                    {/each}
                                </div>
                            {/if}
                        </div>
                        <button class="icon-button" aria-label={app.text('rename')} onclick={startRename}>
                            <Icon name="rename" size={18} />
                        </button>
                        <button class="icon-button destructive" aria-label={app.text('delete')} onclick={deleteOpen}>
                            <Icon name="trash" size={18} />
                        </button>
                    </div>
                </header>
                <div class="history-turns">
                    {#each app.history.segments as segment}
                        <section class="history-turn">
                            <small>{segment.ts} · {app.routeName(segment.route_id)}</small>
                            {#if segment.src}<p>{segment.src}</p>{/if}
                            <strong>{segment.tgt}</strong>
                        </section>
                    {/each}
                </div>
            {/if}
        </article>
    </div>
</div>
