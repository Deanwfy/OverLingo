<script lang="ts">
    import type { AppState } from '../app/state.svelte';
    import Icon from './Icon.svelte';
    import logo from '../favicon.svg';

    let { state }: { state: AppState } = $props();

    const update = $derived(state.update);

    const detail = $derived.by(() => {
        switch (update.stage) {
            case 'checking':
                return state.text('checkingForUpdates');
            case 'upToDate':
                return state.text('upToDate');
            case 'available':
                return state.text('updateAvailable', { version: update.version ?? '' });
            case 'downloading':
                return update.progress === null
                    ? state.text('downloadingUpdate')
                    : state.text('downloadingUpdatePercent', { percent: update.progress });
            case 'ready':
                return state.text('updateReady');
            default:
                return '';
        }
    });

    // Of the update on offer while there is one; otherwise of what is running.
    const notesVersion = $derived(state.updatePending && update.version ? update.version : update.currentVersion);
</script>

<section class="panel about">
    <img src={logo} alt="" width="40" height="40" />
    <div class="about-text">
        <strong>OverLingo {update.currentVersion}</strong>
        <p>
            {#if detail}<span>{detail}</span>{/if}
            {#if update.stage === 'available'}
                <!-- An update the running copy cannot apply in place leaves the download
                     page as the only route, so the link changes what it does rather than going. -->
                {#if update.installable}
                    <button class="doc-link" onclick={() => state.downloadUpdate()}>
                        {state.text('updateNow')}
                    </button>
                {:else}
                    <button class="doc-link" onclick={() => state.openUpdatePage('/releases/latest')}>
                        {state.text('downloadUpdate')}<Icon name="external" size={12} />
                    </button>
                {/if}
            {:else if update.stage === 'ready'}
                <button class="doc-link" onclick={() => state.installUpdate()}>
                    {state.text('installAndRestart')}
                </button>
            {/if}
            <button class="doc-link" onclick={() => state.openUpdatePage(notesVersion ? `/releases/tag/v${notesVersion}` : '/releases')}>
                {state.text('releaseNotes')}<Icon name="external" size={12} />
            </button>
            <button class="doc-link" onclick={() => state.openUpdatePage()}>
                {state.text('viewOnGitHub')}<Icon name="external" size={12} />
            </button>
        </p>
        {#if update.stage === 'failed'}
            <small>{state.text('updateFailed')}</small>
        {:else if update.stage === 'ready' && update.error}
            <small>{state.text('updateInstallFailed')}</small>
        {/if}
        {#if update.stage === 'ready' && state.translationActive}
            <small>{state.text('updateEndsTranslation')}</small>
        {/if}
    </div>
    <button class="button" disabled={state.updateBusy} onclick={() => state.checkForUpdates()}>
        <span class="glyph" class:spinning={update.stage === 'checking'}><Icon name="retry" size={14} /></span>
        {state.text('checkForUpdatesNow')}
    </button>
</section>
