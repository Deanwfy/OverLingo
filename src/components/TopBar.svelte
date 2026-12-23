<script lang="ts">
    import type { AppState } from '../app/state.svelte';
    import type { MainView } from '../app/types';

    let { state }: { state: AppState } = $props();
    const tabs: MainView[] = ['services', 'history', 'general'];
</script>

<header class="app-toolbar" data-tauri-drag-region>
    <div class="traffic-light-space" data-tauri-drag-region></div>

    <nav
        class="primary-navigation"
        aria-label={state.text('navigation')}
        style:--count={tabs.length}
        style:--index={tabs.indexOf(state.view)}
    >
        {#each tabs as tab}
            <button
                aria-current={state.view === tab ? 'page' : undefined}
                onclick={() => state.setView(tab)}
            >{state.text(tab)}</button>
        {/each}
    </nav>
    <div data-tauri-drag-region></div>
</header>
