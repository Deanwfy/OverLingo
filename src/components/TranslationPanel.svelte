<script lang="ts">
    import { ROUTE_IDS, type ControllerSnapshot, type OverlayAction } from '../app/types';
    import { t } from '../core/locale.svelte';
    import PanelFrame from './PanelFrame.svelte';
    import RouteSettingsCard from './RouteSettingsCard.svelte';

    let { state, send, onManageServices }: {
        state: ControllerSnapshot;
        send: (action: OverlayAction) => void;
        onManageServices: () => void;
    } = $props();

    let starting = $derived(state.translationState === 'starting');
    let enabledCount = $derived(
        ROUTE_IDS.filter(routeId => state.routes[routeId].config.enabled !== false).length,
    );
</script>

<PanelFrame kind="translation" label={t('translationPanel')} link={t('manageServices')} onLink={onManageServices}>
    <div class="route-cards">
        {#each ROUTE_IDS as routeId}
            <RouteSettingsCard {routeId} {state} {send} {starting} {enabledCount} />
        {/each}
    </div>
</PanelFrame>
