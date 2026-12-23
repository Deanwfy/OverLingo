<script lang="ts">
    import type { AppState } from '../app/state.svelte';
    import { routeIcon, type SessionSummary } from '../app/types';
    import { formatDate, formatLength } from '../app/format';
    import ExportMenu from './ExportMenu.svelte';
    import Icon from './Icon.svelte';

    let { state: app }: { state: AppState } = $props();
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

{#snippet when(session: SessionSummary)}
    {formatDate(session.created_at)} · <span class="history-length">{formatLength(session.duration_sec)}</span>
{/snippet}

{#snippet summary(session: SessionSummary)}
    <strong>{session.title}</strong>
    <span>{@render when(session)}</span>
{/snippet}

<div class="page history-view">
    <h1 class="visually-hidden">{app.text('history')}</h1>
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
                    <strong>{app.text('selectedCount', { count: picked.length })}</strong>
                    <button class="button ghost" aria-pressed={allPicked} onclick={toggleAll}>{app.text('selectAll')}</button>
                    <button class="button ghost" onclick={stopSelecting}>{app.text('cancel')}</button>
                {:else}
                    <span>{app.text('sessionCount', { count: app.history.items.length })}</span>
                    <button class="button" onclick={() => selecting = true}>{app.text('select')}</button>
                {/if}
            </header>
            <div class="history-list">
                {#each app.history.items as session (session.id)}
                    {#if selecting}
                        <label class="history-item pickable">
                            <span class="tick">
                                <input type="checkbox" bind:group={checked} value={session.id} />
                                <i></i>
                            </span>
                            {@render summary(session)}
                        </label>
                    {:else}
                        <button
                            class="history-item"
                            aria-current={app.history.selected?.id === session.id ? 'true' : undefined}
                            onclick={() => app.history.select(session)}
                        >
                            {@render summary(session)}
                        </button>
                    {/if}
                {/each}
            </div>
            {#if selecting}
                <div class="history-bulk">
                    <ExportMenu state={app} ids={picked} />
                    <button class="button danger-fill" disabled={picked.length === 0} onclick={deletePicked}>
                        {app.text('deleteCount', { count: picked.length })}
                    </button>
                </div>
            {/if}
        {/if}
    </aside>

    <article class="panel history-detail">
        {#if !app.history.selected}
            <div class="history-placeholder">{app.text('selectSession')}</div>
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
                    <p>{@render when(app.history.selected)}</p>
                </div>
                <div class="history-actions">
                    {#key app.history.selected.id}
                        <ExportMenu state={app} ids={[app.history.selected.id]} icon />
                    {/key}
                    <button class="icon-button" aria-label={app.text('rename')} title={app.text('rename')} onclick={startRename}>
                        <Icon name="rename" size={16} />
                    </button>
                    <button class="icon-button danger" aria-label={app.text('delete')} title={app.text('delete')} onclick={deleteOpen}>
                        <Icon name="trash" size={16} />
                    </button>
                </div>
            </header>
            <div class="history-turns">
                {#each app.history.segments as segment}
                    <section class="history-turn" data-route={segment.route_id}>
                        <small>
                            <span role="img" aria-label={app.routeName(segment.route_id)}>
                                <Icon name={routeIcon(segment.route_id)} size={13} />
                            </span>
                            {segment.ts}
                        </small>
                        {#if segment.src}<p>{segment.src}</p>{/if}
                        <strong>{segment.tgt}</strong>
                    </section>
                {/each}
            </div>
        {/if}
    </article>
</div>
