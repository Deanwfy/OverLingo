<script lang="ts">
    import type { ControllerSnapshot, OverlayAction, OverlayPanel, OverlaySettingsPatch } from '../app/types';
    import { t } from '../core/locale.svelte';
    import { fade } from 'svelte/transition';
    import { dragOverlay, sendControllerAction } from '../core/runtime.js';
    import Icon from './Icon.svelte';

    let { state: snapshot, openPanel, recordSaved, onTogglePanel, onDismissNote, send, update }: {
        state: ControllerSnapshot;
        openPanel: OverlayPanel | null;
        // What became of the record of the session just stopped, said in the buttons'
        // place for a moment; null the rest of the time.
        recordSaved: boolean | null;
        onTogglePanel: (panel: OverlayPanel) => void;
        onDismissNote: () => void;
        send: (action: OverlayAction) => void;
        update: (patch: OverlaySettingsPatch) => void;
    } = $props();

    const panels: Array<{ id: OverlayPanel; icon: string; label: string }> = [
        { id: 'settings', icon: 'sliders', label: 'settingsPanel' },
        { id: 'translation', icon: 'translate', label: 'translationPanel' },
    ];

    // Nothing to stop: one wide start button. Otherwise stop and the main button stand
    // where its two ends were.
    let idle = $derived(snapshot.translationState === 'stopped');
    // A session that failed is held like a paused one: its subtitles and record are still
    // there, and resuming tries its routes again.
    let held = $derived(snapshot.translationState === 'paused' || snapshot.translationState === 'failed');
    let mainLabel = $derived(
        held ? 'resume'
            : snapshot.translationState === 'starting' ? 'connecting'
                : 'pause',
    );
    let pinned = $derived(snapshot.config.alwaysOnTop);

    // The split and the merge are played for a change the user watches, never for the
    // state the toolbar is first drawn in.
    let moved = $state(false);
    let shape: boolean | null = null;
    $effect.pre(() => {
        if (shape !== null && shape !== idle) moved = true;
        shape = idle;
    });

    function controlTranslation() {
        send({ type: 'translation', command: held ? 'resume' : 'pause' });
    }

    // Pressing between the buttons moves the subtitle window, not this one: the backend
    // follows the cursor until release and lets this window ride along.
    let dragging = false;

    function beginDrag(event: PointerEvent) {
        const target = event.target as Element;
        // The cursor is where stop was pressed, so the note only goes away under a click.
        if (target.closest('.record-note')) return onDismissNote();
        if (event.button !== 0 || target.closest('button')) return;
        event.preventDefault();
        (event.currentTarget as Element).setPointerCapture(event.pointerId);
        dragging = true;
        void dragOverlay(true);
    }

    function endDrag() {
        if (!dragging) return;
        dragging = false;
        void dragOverlay(false);
    }
</script>

<header
    class="overlay-chrome"
    role="group"
    aria-label={t('moveOverlay')}
    onpointerdown={beginDrag}
    onpointerup={endDrag}
    onpointercancel={endDrag}
>
    <nav aria-label={t('overlayControls')}>
        {#each panels as panel}
            <button
                title={t(panel.label)}
                aria-label={t(panel.label)}
                aria-expanded={openPanel === panel.id}
                onclick={() => onTogglePanel(panel.id)}
            ><Icon name={panel.icon} size={16} /></button>
        {/each}
        <span class="gap"></span>
        <span class="translation-switch" class:idle class:moved class:paused={held}>
            <!-- The fill is drawn apart from the buttons so it can part in two and join again. -->
            <span class="fill" aria-hidden="true">
                <span class="neck"><i class="bridge"></i><i class="bite top"></i><i class="bite bottom"></i></span>
                <i class="blob left"></i>
                <i class="blob right"></i>
            </span>
            {#if idle}
                <button
                    class="start"
                    title={t('start')}
                    aria-label={t('start')}
                    onclick={() => send({ type: 'translation', command: 'start' })}
                ><span class="glyph"><Icon name="play" size={15} /></span></button>
            {:else}
                <button
                    class="stop"
                    title={t('end')}
                    aria-label={t('end')}
                    onclick={() => send({ type: 'translation', command: 'stop' })}
                ><span class="glyph"><Icon name="stop" size={15} /></span></button>
                <button
                    class="main"
                    disabled={snapshot.translationState === 'starting'}
                    title={t(mainLabel)}
                    aria-label={t(mainLabel)}
                    onclick={controlTranslation}
                >
                    <!-- The wrapper outlives what it holds, so the entrance plays once per start. -->
                    <span class="glyph">
                        {#if snapshot.translationState === 'starting'}
                            <span class="glyph spinning"><Icon name="spinner" size={15} /></span>
                        {:else}
                            <Icon name={held ? 'play' : 'pause'} size={15} />
                        {/if}
                    </span>
                </button>
            {/if}
        </span>
        <span class="gap"></span>
        <button
            class="pin"
            title={t(pinned ? 'unpinOverlay' : 'pinOverlay')}
            aria-label={t(pinned ? 'unpinOverlay' : 'pinOverlay')}
            aria-pressed={pinned}
            onclick={() => update({ alwaysOnTop: !pinned })}
        ><Icon name={pinned ? 'pinned' : 'pin'} size={16} /></button>
        <button
            title={t('hideOverlay')}
            aria-label={t('hideOverlay')}
            onclick={() => void sendControllerAction({ type: 'hide' })}
        ><Icon name="minimise" size={16} /></button>
    </nav>
    {#if recordSaved !== null}
        <p class="record-note" class:ticked={recordSaved} class:failed={!recordSaved} role="status" transition:fade={{ duration: 140 }}>
            <Icon name={recordSaved ? 'check' : 'alert'} size={16} />
            <span>{t(recordSaved ? 'recordSaved' : 'recordSaveFailed')}</span>
        </p>
    {/if}
</header>
