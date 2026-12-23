<script lang="ts">
    import { onMount } from 'svelte';
    import { AppState } from './app/state.svelte';
    import ConfirmDialog from './components/ConfirmDialog.svelte';
    import GeneralView from './components/GeneralView.svelte';
    import HistoryView from './components/HistoryView.svelte';
    import ServicesView from './components/ServicesView.svelte';
    import TopBar from './components/TopBar.svelte';

    const state = new AppState();

    onMount(() => {
        void state.init();
        return () => state.destroy();
    });
</script>

<svelte:head>
    <title>OverLingo</title>
</svelte:head>

{#if state.loading}
    <div class="launch-screen" aria-label={state.text('loading')}>
        <span></span>
    </div>
{:else}
    <div class="app-shell">
        <TopBar {state} />
        <main>
            {#if state.view === 'services'}
                <ServicesView {state} />
            {:else if state.view === 'history'}
                <HistoryView {state} />
            {:else}
                <GeneralView {state} />
            {/if}
        </main>
    </div>

    <div
        class:visible={state.toastVisible}
        class:error={state.toastIsError}
        class="toast"
        role="status"
        aria-live="polite"
        ontransitionend={() => state.toastFaded()}
    >
        {state.toastMessage}
    </div>

    <ConfirmDialog confirm={state.confirm} />
{/if}
