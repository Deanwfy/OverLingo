<script lang="ts">
    // A stored setting is shown, not edited in place: the field only appears to enter a
    // first value or once the user asks to replace the stored one.
    let {
        saved,
        secret = false,
        placeholder,
        label,
        disabled,
        text,
        onsave,
        onclear,
    }: {
        /** What is stored, as it may be shown; empty when nothing is. */
        saved: string;
        secret?: boolean;
        placeholder: string;
        label: string;
        disabled: boolean;
        text: (key: string) => string;
        onsave: (value: string) => boolean | Promise<boolean>;
        onclear: () => boolean | Promise<boolean>;
    } = $props();

    let draft = $state('');
    let replacing = $state(false);

    function stopEditing() {
        draft = '';
        replacing = false;
    }

    async function save() {
        if (await onsave(draft.trim())) stopEditing();
    }

    async function clear() {
        if (await onclear()) stopEditing();
    }
</script>

{#if saved && !replacing}
    <div class="saved-field">
        <code>{saved}</code>
        <button class="secondary-button" {disabled} onclick={() => replacing = true}>
            {text('replace')}
        </button>
        <button class="secondary-button destructive" {disabled} onclick={clear}>
            {text('clear')}
        </button>
    </div>
{:else}
    <form class="saved-field" onsubmit={(event) => { event.preventDefault(); save(); }}>
        <!-- svelte-ignore a11y_autofocus -->
        <input
            type="text"
            class:secret
            bind:value={draft}
            {disabled}
            autofocus={replacing}
            autocomplete="off"
            spellcheck="false"
            {placeholder}
            aria-label={label}
        />
        <button class="secondary-button" disabled={disabled || !draft.trim()}>{text('save')}</button>
        {#if replacing}
            <button type="button" class="secondary-button" onclick={stopEditing}>{text('cancel')}</button>
        {/if}
    </form>
{/if}
