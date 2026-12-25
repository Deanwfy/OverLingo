<script lang="ts">
    import { onMount } from 'svelte';
    import type {
        ControllerSnapshot,
        MainView,
        PacksWanted,
        OverlayAction,
        OverlayPanel,
        PanelShown,
        OverlaySettingsPatch,
        RouteConfig,
        RouteId,
    } from './app/types';
    import DisplayPanel from './components/DisplayPanel.svelte';
    import OverlayToolbar from './components/OverlayToolbar.svelte';
    import TranslationPanel from './components/TranslationPanel.svelte';
    import { setLocale } from './core/locale.svelte';
    import {
        onOverlayOutsideClick,
        onOverlayPanel,
        onOverlayPointerHover,
        onOverlayRecordClosed,
        overlayPanelDrawn,
        overlayPanelPainted,
        sendControllerAction,
        setOverlayChromeSize,
        setOverlayNoting,
        setOverlayPanel,
        showSettingsWindow,
        subscribeController,
    } from './core/runtime.js';

    // One page serves both control windows; the backend opens the panel's with ?view=panel.
    // The browser preview mounts both in one page and says which is which instead.
    let { view = new URLSearchParams(location.search).get('view') === 'panel' ? 'panel' : 'toolbar' }: {
        view?: 'toolbar' | 'panel';
    } = $props();

    // Only ever replaced whole, so no need for a deep proxy.
    let chromeState = $state.raw<ControllerSnapshot | null>(null);
    let openPanel = $state<OverlayPanel | null>(null);
    // What the panel window draws. It outlives `openPanel`: a hidden window keeps its
    // content, so the size it last reported stays true until another panel is asked for.
    let drawn = $state<OverlayPanel>('translation');
    // Counts the openings, so each one plays the entrance again.
    let opening = $state(0);
    // Whether the panel was opened below the toolbar, for want of room above it.
    let below = $state(false);
    // The opening whose window has been made visible: the entrance waits for that.
    let seen = $state(0);
    let pointerOverControls = $state(false);
    let shell = $state<HTMLElement | null>(null);
    let recordSaved = $state<boolean | null>(null);
    let noteTimer = 0;

    onMount(() => {
        const stoppers: Array<() => void> = [];
        void subscribeController(view, (payload: ControllerSnapshot) => {
            chromeState = payload;
            setLocale(payload.locale);
        }).then((stop: () => void) => stoppers.push(stop));
        void onOverlayPanel((panel: OverlayPanel | null) => {
            // Asked for again while open (a refused start points at it): it stays as it is.
            const reopened = panel !== null && panel !== openPanel;
            openPanel = panel;
            if (!reopened) return;
            drawn = panel!;
            opening += 1;
        }).then((stop: () => void) => stoppers.push(stop));
        if (view === 'panel') {
            void onOverlayOutsideClick(closePanel).then((stop: () => void) => stoppers.push(stop));
            window.addEventListener('keydown', dismissOnEscape);
        } else {
            void onOverlayPointerHover((hovering: boolean) => {
                pointerOverControls = hovering;
            }).then((stop: () => void) => stoppers.push(stop));
            void onOverlayRecordClosed(noteRecord).then((stop: () => void) => stoppers.push(stop));
        }
        return () => {
            for (const stop of stoppers) stop();
            window.removeEventListener('keydown', dismissOnEscape);
        };
    });

    // Each opening is reported once drawn, which is what shows the window. Measured here
    // and not left to the observer below: a hidden webview lays out on demand only. It
    // paints nothing either, and frames only run again with the window on screen, so
    // the second one after that says the panel is there to be seen.
    $effect(() => {
        if (view !== 'panel' || !shell || !openPanel) return;
        const opened = opening;
        void overlayPanelDrawn({ panel: openPanel, width: shell.offsetWidth, height: shell.offsetHeight })
            .then((shown: PanelShown | null) => {
                if (!shown) return;
                below = shown.below;
                requestAnimationFrame(() => requestAnimationFrame(() => {
                    void overlayPanelPainted(shown.generation).finally(() => seen = opened);
                }));
            });
    });

    // The window is sized to the content, so every change in it is reported.
    $effect(() => {
        if (!shell) return;
        const observer = new ResizeObserver(() => {
            void setOverlayChromeSize({ width: shell!.offsetWidth, height: shell!.offsetHeight });
        });
        observer.observe(shell);
        return () => observer.disconnect();
    });

    // A failure is given longer: it is the one that has to be read.
    function noteRecord(saved: boolean) {
        clearTimeout(noteTimer);
        recordSaved = saved;
        void setOverlayNoting(true);
        noteTimer = window.setTimeout(dismissNote, saved ? 1600 : 3200);
    }

    function dismissNote() {
        clearTimeout(noteTimer);
        recordSaved = null;
        void setOverlayNoting(false);
    }

    function togglePanel(panel: OverlayPanel) {
        const next = openPanel === panel ? null : panel;
        if (next === 'translation') send({ type: 'requestCaptureOptions' });
        void setOverlayPanel(next);
    }

    function closePanel() {
        if (openPanel) void setOverlayPanel(null);
    }

    function dismissOnEscape(event: KeyboardEvent) {
        if (event.key === 'Escape') closePanel();
    }

    function send(action: OverlayAction) {
        if (action.type === 'routeSettings') showRouteChange(action.routeId, action.patch);
        if (action.type === 'route') showRouteChange(action.routeId, { enabled: action.enabled });
        void sendControllerAction(action);
    }

    // Shown at once; the snapshot that follows confirms or corrects it.
    function showRouteChange(routeId: RouteId, change: Partial<RouteConfig>) {
        if (!chromeState) return;
        const route = chromeState.routes[routeId];
        chromeState = {
            ...chromeState,
            routes: { ...chromeState.routes, [routeId]: { ...route, config: { ...route.config, ...change } } },
        };
    }

    function update(patch: OverlaySettingsPatch) {
        if (!chromeState) return;
        if (patch.showOriginal === false && !chromeState.config.showTranslation) {
            patch.showTranslation = true;
        }
        if (patch.showTranslation === false && !chromeState.config.showOriginal) {
            patch.showOriginal = true;
        }
        chromeState = {
            ...chromeState,
            config: { ...chromeState.config, ...patch },
        };
        send({ type: 'settings', patch });
    }

    async function leaveFor(page: MainView, packs: PacksWanted | null = null) {
        closePanel();
        await showSettingsWindow(page, packs);
    }
</script>

{#if chromeState}
    <main
        class="overlay-chrome-shell"
        class:revealed={view === 'panel' || pointerOverControls || openPanel !== null || recordSaved !== null}
        class:closing={view === 'panel' && openPanel === null}
        class:below
        class:seen={seen === opening}
        data-view={view}
        bind:this={shell}
    >
        {#if view === 'toolbar'}
            <OverlayToolbar
                state={chromeState}
                {openPanel}
                {recordSaved}
                onTogglePanel={togglePanel}
                onDismissNote={dismissNote}
                {send}
                {update}
            />
        {:else}
            {#key opening}
                {#if drawn === 'translation'}
                    <TranslationPanel
                        state={chromeState}
                        open={openPanel === 'translation'}
                        {send}
                        onManageServices={() => leaveFor('services')}
                        onPacks={(engine, languages) => leaveFor('services', { engine, languages })}
                    />
                {:else}
                    <DisplayPanel state={chromeState} {update} onMoreSettings={() => leaveFor('general')} />
                {/if}
            {/key}
        {/if}
    </main>
{/if}
