<script lang="ts">
    import type { ConfirmState } from '../app/confirm.svelte';
    import { t } from '../core/locale.svelte';

    let { confirm }: { confirm: ConfirmState } = $props();

    // Focus rests on the dialog, not on a button: Return answers nothing until the user
    // tabs to a choice, and Escape still cancels.
    function open(node: HTMLDialogElement) {
        node.showModal();
        node.focus();
    }
</script>

{#if confirm.request}
    <!-- Every way out is the dialog's own close, which hands focus back where it was. The
         dialog itself is only hit outside the form, on the backdrop; Escape is the key for it. -->
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
    <dialog
        use:open
        class="confirm-dialog"
        tabindex="-1"
        aria-labelledby="confirm-dialog-title"
        onclose={(event) => confirm.answer(event.currentTarget.returnValue === 'confirm')}
        onclick={(event) => { if (event.target === event.currentTarget) event.currentTarget.close(); }}
    >
        <form method="dialog">
            <h2 id="confirm-dialog-title">{confirm.request.title}</h2>
            {#if confirm.request.detail}
                <p>{confirm.request.detail}</p>
            {/if}
            <footer>
                <button class="button">{t('cancel')}</button>
                <button class={['button', confirm.request.plain ? 'primary' : 'danger-fill']} value="confirm">{confirm.request.confirmLabel}</button>
            </footer>
        </form>
    </dialog>
{/if}
