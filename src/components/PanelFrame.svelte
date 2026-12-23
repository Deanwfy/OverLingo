<script lang="ts">
    import type { Snippet } from 'svelte';
    import Icon from './Icon.svelte';
    import { scrollThumb } from './scrollThumb';

    // What both of the toolbar's panels are: a sheet that scrolls, ending in a link to
    // the main window's page on the same subject.
    let { kind, label, link, onLink, children }: {
        kind: 'translation' | 'display';
        label: string;
        link: string;
        onLink: () => void;
        children: Snippet;
    } = $props();
</script>

<div class="overlay-panel-host" use:scrollThumb>
    <section class="overlay-panel {kind}" aria-label={label}>
        {@render children()}
        <button class="panel-link" onclick={onLink}>{link}<Icon name="chevron" size={14} /></button>
    </section>
</div>
