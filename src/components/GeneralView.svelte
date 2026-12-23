<script lang="ts">
    import type { AppState } from '../app/state.svelte';
    import AboutRow from './AboutRow.svelte';
    import Icon from './Icon.svelte';

    let { state }: { state: AppState } = $props();
</script>

<div class="page general-view">
    <h1 class="visually-hidden">{state.text('general')}</h1>
    <section class="panel rows">
        <label class="row">
            <span class="row-label"><strong>{state.text('language')}</strong></span>
            <select value={state.config.locale} onchange={(event) => state.updateLocale(event.currentTarget.value as typeof state.config.locale)}>
                <option value="auto">{state.text('automatic')}</option>
                <option value="en">English</option>
                <option value="es">Español</option>
                <option value="ja">日本語</option>
                <option value="ko">한국어</option>
                <option value="vi">Tiếng Việt</option>
                <option value="zh-Hans">简体中文</option>
            </select>
        </label>
        <label class="row">
            <span class="row-label">
                <strong>{state.text('launchAtLogin')}</strong>
                <small>{state.text('launchAtLoginHint')}</small>
                {#if state.autostartNeedsApproval}
                    <small>{state.text('launchAtLoginNeedsApproval')}</small>
                    <button class="doc-link" onclick={() => state.openAutostartSettings()}>
                        {state.text('openLoginItemsSettings')}<Icon name="external" size={12} />
                    </button>
                {/if}
            </span>
            <span class="switch">
                <input
                    type="checkbox"
                    checked={state.autostartEnabled}
                    disabled={state.autostartLoading}
                    onchange={(event) => state.updateAutostart(event.currentTarget.checked)}
                />
                <i></i>
            </span>
        </label>
        <label class="row">
            <span class="row-label"><strong>{state.text('autoCheckUpdates')}</strong></span>
            <span class="switch">
                <input
                    type="checkbox"
                    checked={state.update.autoCheck}
                    onchange={(event) => state.updateAutoCheck(event.currentTarget.checked)}
                />
                <i></i>
            </span>
        </label>
    </section>
    <AboutRow {state} />
</div>
