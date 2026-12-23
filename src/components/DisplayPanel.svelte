<script lang="ts">
    import type { ControllerSnapshot, OverlayLayout, OverlaySettingsPatch } from '../app/types';
    import { t } from '../core/locale.svelte';
    import Icon from './Icon.svelte';
    import PanelFrame from './PanelFrame.svelte';
    import Segmented from './Segmented.svelte';

    let { state, update, onMoreSettings }: {
        state: ControllerSnapshot;
        update: (patch: OverlaySettingsPatch) => void;
        onMoreSettings: () => void;
    } = $props();

    const contents = ['showOriginal', 'showTranslation'] as const;

    // Mirrors normalize_overlay() in app_config.rs.
    const FONT_SCALE_RANGE = { min: 0.5, max: 2 };
    let fontScaleRatio = $derived(
        (state.config.fontScale - FONT_SCALE_RANGE.min) / (FONT_SCALE_RANGE.max - FONT_SCALE_RANGE.min),
    );

    const layouts = $derived<Array<{ value: OverlayLayout; label: string }>>([
        { value: 'split', label: t('layoutSplit') },
        { value: 'merged', label: t('layoutMerged') },
    ]);
</script>

<PanelFrame kind="display" label={t('settingsPanel')} link={t('moreSettings')} onLink={onMoreSettings}>
    <div class="rows">
        <div class="row">
            <span class="row-label"><strong>{t('subtitleContent')}</strong></span>
            <div class="chips" role="group" aria-label={t('subtitleContent')}>
                {#each contents as field}
                    <button aria-pressed={state.config[field]} onclick={() => update({ [field]: !state.config[field] })}>
                        {#if state.config[field]}<Icon name="check" size={12} />{/if}{t(field)}
                    </button>
                {/each}
            </div>
        </div>
        <div class="row">
            <span class="row-label"><strong>{t('subtitleLayout')}</strong></span>
            <Segmented
                label={t('subtitleLayout')}
                options={layouts}
                value={state.config.layout}
                onchange={(layout) => update({ layout })}
            />
        </div>
        <label class="row">
            <span class="row-label"><strong>{t('subtitleSize')}</strong></span>
            <input
                type="range"
                min={FONT_SCALE_RANGE.min}
                max={FONT_SCALE_RANGE.max}
                step="0.01"
                value={state.config.fontScale}
                style:--fill-ratio={fontScaleRatio}
                oninput={(event) => update({ fontScale: Number(event.currentTarget.value) })}
            />
            <output>{Math.round(state.config.fontScale * 100)}%</output>
        </label>
        <label class="row">
            <span class="row-label"><strong>{t('opacity')}</strong></span>
            <input
                type="range"
                min="0"
                max="100"
                step="1"
                value={state.config.opacity * 100}
                style:--fill-ratio={state.config.opacity}
                oninput={(event) => update({ opacity: Number(event.currentTarget.value) / 100 })}
            />
            <output>{Math.round(state.config.opacity * 100)}%</output>
        </label>
        <label class="row">
            <span class="row-label"><strong>{t('clickThrough')}</strong></span>
            <span class="switch">
                <input
                    type="checkbox"
                    checked={state.config.clickThrough}
                    onchange={() => update({ clickThrough: !state.config.clickThrough })}
                />
                <i></i>
            </span>
        </label>
    </div>
</PanelFrame>
