export interface ConfirmRequest {
    title: string;
    detail?: string;
    /** Names what goes ahead, so the button reads as the action and not as "OK". */
    confirmLabel: string;
    /** For a question whose answer destroys nothing. */
    plain?: boolean;
}

/** One question at a time, asked before something that cannot be taken back. */
export class ConfirmState {
    request = $state.raw<ConfirmRequest | null>(null);

    private settle: ((confirmed: boolean) => void) | null = null;

    ask(request: ConfirmRequest) {
        this.settle?.(false);
        this.request = request;
        return new Promise<boolean>(resolve => {
            this.settle = resolve;
        });
    }

    answer(confirmed: boolean) {
        this.settle?.(confirmed);
        this.settle = null;
        this.request = null;
    }
}
