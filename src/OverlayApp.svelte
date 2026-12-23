<script lang="ts">
    import { onMount } from 'svelte';
    import { ROUTE_IDS, type ControllerSnapshot, type OverlayAction, type OverlayPanel } from './app/types';
    import OverlaySubtitles from './components/OverlaySubtitles.svelte';
    import { reducedMotion } from './app/glide';
    import { setLocale, t } from './core/locale.svelte';
    import {
        dismissOverlayChrome,
        dragOverlay,
        onOverlayCentred,
        onOverlayPanel,
        onOverlayPointerHover,
        sendControllerAction,
        setOverlayInteractiveHeight,
        subscribeController,
    } from './core/runtime.js';

    // A little slack below a notice so its buttons stay reachable near the edge.
    const NOTICE_MARGIN = 8;
    // The window system no longer moves or resizes this window: with clicks passing
    // through, its edges are only reachable through the pointer watcher's band, so the
    // handles are drawn here and the backend follows the cursor. Edges move, corners resize.
    // The window system's own drag was tried and dropped: across displays it leaves the
    // transparent box smeared in stair-steps until release.
    const EDGES = ['n', 's', 'e', 'w'];
    const CORNERS = ['ne', 'nw', 'se', 'sw'];
    let dragging = false;
    // The fade in overlay.css (`turns-out`).
    const LEAVE_TIME = 200;

    let overlayState = $state<ControllerSnapshot | null>(null);
    let pointerOverControls = $state(false);
    // An empty box stays empty, except while its looks are being set.
    let previewing = $state(false);
    // Held on the middle of the screen by the drag.
    let centred = $state(false);
    // Stopping empties the box at once; what it showed is kept this long, to fade.
    let leaving = $state.raw<ControllerSnapshot | null>(null);
    let leaveTimer = 0;
    let reportedHeight = 0;
    let activeRouteCount = $derived(
        ROUTE_IDS.filter(routeId => overlayState?.routes[routeId]?.config.enabled !== false).length,
    );
    // A single route already occupies the whole overlay, so merging only means anything
    // with two of them.
    let merged = $derived(activeRouteCount > 1 && overlayState?.config.layout === 'merged');
    let failedRouteCount = $derived(
        ROUTE_IDS.filter(routeId => overlayState?.routes[routeId]?.state === 'failed').length,
    );

    onMount(() => {
        const stoppers: Array<() => void> = [];
        void subscribeController('overlay', (payload: ControllerSnapshot) => {
            keepLeaving(payload);
            overlayState = payload;
            setLocale(payload.locale);
        }).then((stop: () => void) => stoppers.push(stop));
        void onOverlayPointerHover((hovering: boolean) => {
            pointerOverControls = hovering;
        }).then((stop: () => void) => stoppers.push(stop));
        void onOverlayPanel((panel: OverlayPanel | null) => {
            previewing = panel === 'settings';
        }).then((stop: () => void) => stoppers.push(stop));
        void onOverlayCentred((held: boolean) => {
            centred = held;
        }).then((stop: () => void) => stoppers.push(stop));
        window.addEventListener('resize', reportInteractiveHeight);
        return () => {
            for (const stop of stoppers) stop();
            window.removeEventListener('resize', reportInteractiveHeight);
        };
    });

    function keepLeaving(next: ControllerSnapshot) {
        const last = overlayState;
        if (next.translationState !== 'stopped') {
            leaving = null;
        } else if (last && last.translationState !== 'stopped' && !reducedMotion()) {
            leaving = last;
            clearTimeout(leaveTimer);
            leaveTimer = window.setTimeout(() => (leaving = null), LEAVE_TIME);
        }
    }

    $effect(() => {
        void failedRouteCount;
        reportInteractiveHeight();
    });

    // Clicks pass through the box, so a failure notice with buttons in it has to claim
    // a strip below the top edge or the user cannot reach its own actions.
    function reportInteractiveHeight() {
        const box = document.querySelector('.overlay-shell')?.getBoundingClientRect();
        const height = Math.ceil(Math.max(0, ...[...document.querySelectorAll('.route-failure')]
            .map(element => element.getBoundingClientRect().bottom - (box?.top ?? 0) + NOTICE_MARGIN)));
        if (height === reportedHeight) return;
        reportedHeight = height;
        void setOverlayInteractiveHeight(height);
    }

    function onPointerDown() {
        void dismissOverlayChrome();
    }

    function beginHandle(event: PointerEvent, corner?: string) {
        if (event.button !== 0) return;
        event.preventDefault();
        (event.currentTarget as Element).setPointerCapture(event.pointerId);
        dragging = true;
        void dragOverlay(true, corner ?? null);
    }

    function endHandle() {
        if (!dragging) return;
        dragging = false;
        void dragOverlay(false);
    }

    function send(action: OverlayAction) {
        void sendControllerAction(action);
    }
</script>

<svelte:document onpointerdown={onPointerDown} />

{#if overlayState}
    <main
        class="overlay-shell"
        class:pointer-over-controls={pointerOverControls}
        class:centred
        style:--active-route-count={merged ? 1 : Math.max(activeRouteCount, 1)}
        style:--overlay-opacity={overlayState.config.opacity}
        style:--font-scale={overlayState.config.fontScale}
    >
        <OverlaySubtitles state={overlayState} {leaving} {merged} {previewing} {send} />
    </main>
    {#each EDGES as edge}
        <div
            class="overlay-handle"
            role="separator"
            aria-label={t('moveOverlay')}
            data-edge={edge}
            onpointerdown={(event) => beginHandle(event)}
            onpointerup={endHandle}
            onpointercancel={endHandle}
        ></div>
    {/each}
    {#each CORNERS as corner}
        <div
            class="overlay-handle"
            role="separator"
            aria-label={t('resizeOverlay')}
            data-edge={corner}
            onpointerdown={(event) => beginHandle(event, corner)}
            onpointerup={endHandle}
            onpointercancel={endHandle}
        ></div>
    {/each}
{/if}
