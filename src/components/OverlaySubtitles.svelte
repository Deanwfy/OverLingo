<script lang="ts">
    import { tick } from 'svelte';
    import { glide, reducedMotion } from '../app/glide';
    import {
        ROUTE_IDS,
        routeIcon,
        type ControllerSnapshot,
        type OverlayAction,
        type RouteConfig,
        type RouteId,
        type RouteState,
    } from '../app/types';
    import { mergeTimeline } from '../app/timeline';
    import { t } from '../core/locale.svelte';
    import { translationDirection } from '../core/languages.js';
    import { readableRuntimeError } from '../core/errors.js';
    import Icon from './Icon.svelte';

    let { state, leaving, merged, previewing, send }: {
        state: ControllerSnapshot;
        // What the box showed when the session stopped, while that fades out.
        leaving: ControllerSnapshot | null;
        merged: boolean;
        // The settings panel is open: an empty box shows what a turn would look like.
        previewing: boolean;
        send: (action: OverlayAction) => void;
    } = $props();

    let content = $derived(leaving ?? state);
    let timeline = $derived(merged ? mergeTimeline(content.routes, ROUTE_IDS) : []);
    let shown = $derived(ROUTE_IDS.filter(routeId => state.routes[routeId]?.config.enabled !== false));

    const routeName = (routeId: RouteId) => t(routeId === 'system' ? 'systemAudio' : 'microphone');

    function direction(route: RouteConfig) {
        return translationDirection(route.sourceLanguage, route.targetLanguage, state.locale);
    }

    function routeStatus(phase: RouteState) {
        if (phase === 'connecting' || phase === 'reconnecting') return phase;
        return phase === 'reconfiguring' ? 'applyingSettings' : '';
    }

    // A route with something to report shows its capsule whether or not it is reached for.
    function noted(routeId: RouteId) {
        const phase = state.routes[routeId].state;
        return phase === 'failed' || routeStatus(phase) !== '';
    }

    // Nothing running: the header says, in the middle of the box, what it is set to hear
    // and to translate into. Starting takes it back to its corner.
    let idle = $derived(state.translationState === 'stopped' && !previewing);
    let previews = $derived(previewing && !leaving);

    // What the capsules say: when any of it changes they change width, and with `idle`
    // their place. A failure is left out of the resizing, since it wraps.
    let said = $derived(JSON.stringify(ROUTE_IDS.map(routeId => {
        const route = state.routes[routeId];
        return [route.state === 'failed', routeStatus(route.state), direction(route.config)];
    })));

    $effect.pre(() => {
        void idle;
        void said;
        if (reducedMotion()) return;
        const land = glide(
            [...document.querySelectorAll<HTMLElement>('.route-head')],
            head => !head.classList.contains('failed'),
        );
        void tick().then(land);
    });

    function routeIsEmpty(routeId: RouteId) {
        const route = state.routes[routeId];
        return !route || (route.turns.length === 0 && !route.draft.original && !route.draft.translation);
    }

    // Names the sentence a draft belongs to: the finished turn before it. A draft that
    // only gains words keeps its element; the next sentence gets a new one, which is
    // what plays the entrance.
    function sentence(routeId: RouteId) {
        return content.routes[routeId].turns.at(-1)?.timestamp ?? '';
    }
</script>

{#snippet source(routeId: RouteId)}
    <span class="route-source" role="img" aria-label={routeName(routeId)} data-route={routeId}>
        <Icon name={routeIcon(routeId)} size={15} />
    </span>
{/snippet}

{#snippet routeHeader(routeId: RouteId)}
    {@const routeState = state.routes[routeId]}
    {@const status = routeStatus(routeState.state)}
    {@const failed = routeState.state === 'failed'}
    <!-- One capsule whatever it says: where the route goes, what it is doing, or why it stopped. -->
    <span class="route-head" class:quiet={!noted(routeId)} class:failed>
        {@render source(routeId)}
        {#if failed}
            {@const message = readableRuntimeError(routeState.error, t)}
            <span class="route-failure" role="alert">
                <Icon name="alert" size={14} />
                <span title={message}>{message}</span>
                <button onclick={() => send({ type: 'retryRoute', routeId })}>{t('retryRoute')}</button>
            </span>
        {:else}
            {#key status}
                <span class="route-label">{status ? t(status) : direction(routeState.config)}</span>
            {/key}
        {/if}
    </span>
{/snippet}

{#snippet turn(routeId: RouteId, original: string, translation: string, draft: boolean)}
    <!-- Each line says what language it is in: Chinese and Japanese share characters
         that are drawn differently, and the page's own language is the interface's. -->
    {@const route = content.routes[routeId].config}
    {#key draft && sentence(routeId)}
        <article class="overlay-turn" class:draft>
            {#if content.config.showOriginal && original}<p lang={route.sourceLanguage}>{original}</p>{/if}
            {#if content.config.showTranslation && translation}<strong lang={route.targetLanguage}>{translation}</strong>{/if}
        </article>
    {/key}
{/snippet}

{#snippet empty()}
    <article class="overlay-turn overlay-empty">
        {#if state.config.showOriginal}<p>{t('emptyOriginal')}</p>{/if}
        {#if state.config.showTranslation}<strong>{t('emptyTranslation')}</strong>{/if}
    </article>
{/snippet}

<div class="overlay-routes" class:idle>
    {#if merged}
        {@const vacant = previews && timeline.length === 0}
        <section class="overlay-route" class:noted={ROUTE_IDS.some(noted)}>
            <header>
                {#each ROUTE_IDS as routeId}
                    {@render routeHeader(routeId)}
                {/each}
            </header>
            <div class="overlay-turns" class:sourced={!vacant} class:leaving>
                {#each timeline as entry, index}
                    <!-- Whoever keeps talking is named once, at the first of their turns. -->
                    {#if timeline[index - 1]?.routeId !== entry.routeId}
                        {@render source(entry.routeId)}
                    {/if}
                    {@render turn(entry.routeId, entry.original, entry.translation, entry.draft)}
                {/each}
                {#if vacant}{@render empty()}{/if}
            </div>
        </section>
    {:else}
        {#each shown as routeId}
            {@const routeState = content.routes[routeId]}
            <section class="overlay-route" class:noted={noted(routeId)}>
                <header>{@render routeHeader(routeId)}</header>
                <div class="overlay-turns" class:leaving>
                    {#each routeState.turns as item}
                        {@render turn(routeId, item.original, item.translation, false)}
                    {/each}
                    {#if routeState.draft.original || routeState.draft.translation}
                        {@render turn(routeId, routeState.draft.original, routeState.draft.translation, true)}
                    {/if}
                    {#if previews && routeIsEmpty(routeId)}{@render empty()}{/if}
                </div>
            </section>
        {/each}
    {/if}
</div>
