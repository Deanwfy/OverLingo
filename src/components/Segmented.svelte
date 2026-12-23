<script lang="ts" generics="T extends string">
    // One of a few, with a highlight that slides to the chosen one.
    let { label, options, value, onchange }: {
        label: string;
        options: Array<{ value: T; label: string }>;
        value: T;
        onchange: (value: T) => void;
    } = $props();
</script>

<div
    class="segmented"
    role="radiogroup"
    aria-label={label}
    style:--count={options.length}
    style:--index={options.findIndex(option => option.value === value)}
>
    {#each options as option}
        <button
            role="radio"
            aria-checked={option.value === value}
            onclick={() => onchange(option.value)}
        >{option.label}</button>
    {/each}
</div>
