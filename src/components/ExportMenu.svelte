<script module lang="ts">
    import type { SessionExportFormat, SessionExportMode } from '../app/types';

    // Kept while the app runs, and shared by the two places that export.
    const choice = $state<{ format: SessionExportFormat; mode: SessionExportMode }>({
        format: 'text',
        mode: 'both',
    });
</script>

<script lang="ts">
    import type { AppState } from '../app/state.svelte';
    import Icon from './Icon.svelte';
    import Segmented from './Segmented.svelte';

    let { state: app, ids, icon = false }: { state: AppState; ids: string[]; icon?: boolean } = $props();
    let open = $state(false);
    let anchor: HTMLElement;

    const formats: Array<{ value: SessionExportFormat; label: string }> = [
        { value: 'text', label: 'TXT' },
        { value: 'srt', label: 'SRT' },
    ];
    const modes = $derived<Array<{ value: SessionExportMode; label: string }>>([
        { value: 'source', label: app.text('showOriginal') },
        { value: 'target', label: app.text('showTranslation') },
        { value: 'both', label: app.text('exportBoth') },
    ]);

    function run() {
        open = false;
        void app.history.export(ids, choice.format, choice.mode);
    }

    function dismiss(event: Event) {
        if (!anchor.contains(event.target as Node)) open = false;
    }
</script>

<svelte:document onclick={dismiss} onkeydown={(event) => { if (event.key === 'Escape') open = false; }} />

<div class="menu-anchor" bind:this={anchor}>
    <button
        class={icon ? 'icon-button' : 'button'}
        aria-expanded={open}
        aria-haspopup="dialog"
        aria-label={icon ? app.text('export') : undefined}
        title={icon ? app.text('export') : undefined}
        disabled={ids.length === 0}
        onclick={() => open = !open}
    >
        {#if icon}<Icon name="export" size={16} />{:else}{app.text('export')}{/if}
    </button>
    {#if open}
        <div class="export-menu" role="dialog" aria-label={app.text('export')}>
            <div class="export-choice">
                <span>{app.text('exportFormat')}</span>
                <Segmented
                    label={app.text('exportFormat')}
                    options={formats}
                    value={choice.format}
                    onchange={(format) => choice.format = format}
                />
            </div>
            <div class="export-choice">
                <span>{app.text('exportContent')}</span>
                <Segmented
                    label={app.text('exportContent')}
                    options={modes}
                    value={choice.mode}
                    onchange={(mode) => choice.mode = mode}
                />
            </div>
            <button class="button primary" onclick={run}>{app.text('export')}</button>
        </div>
    {/if}
</div>
