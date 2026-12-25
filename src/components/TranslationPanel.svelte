<script lang="ts">
    import { ROUTE_IDS, type ControllerSnapshot, type OverlayAction } from '../app/types';
    import { t } from '../core/locale.svelte';
    import PanelFrame from './PanelFrame.svelte';
    import RouteSettingsCard from './RouteSettingsCard.svelte';

    let { state, open, send, onManageServices, onPacks }: {
        state: ControllerSnapshot;
        /** The hidden panel window keeps its content, so being drawn is not being seen. */
        open: boolean;
        send: (action: OverlayAction) => void;
        onManageServices: () => void;
        onPacks: (engine: string, languages: string[]) => void;
    } = $props();

    let starting = $derived(state.translationState === 'starting');
    let enabledCount = $derived(
        ROUTE_IDS.filter(routeId => state.routes[routeId].config.enabled !== false).length,
    );

    // What the machine has downloaded can change behind the app: asked again when the
    // panel opens, and for as long as it shows a route waiting on a download.
    let waiting = $derived(ROUTE_IDS.some(routeId => state.routes[routeId].needs.length > 0));
    $effect(() => {
        if (!open) return;
        send({ type: 'refreshAssets' });
        if (!waiting) return;
        const timer = setInterval(() => send({ type: 'refreshAssets' }), 4000);
        return () => clearInterval(timer);
    });
</script>

<PanelFrame kind="translation" label={t('translationPanel')} link={t('manageServices')} onLink={onManageServices}>
    <div class="route-cards">
        {#each ROUTE_IDS as routeId}
            <RouteSettingsCard {routeId} {state} {send} {starting} {enabledCount} {onPacks} />
        {/each}
    </div>
</PanelFrame>
