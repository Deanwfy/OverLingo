import { currentLocale, t } from '../core/locale.svelte';

/** How long something lasted, in the interface's own units and from the largest one it reaches. */
export function formatLength(seconds: number) {
    const [h, m, s] = [Math.floor(seconds / 3600), Math.floor(seconds % 3600 / 60), seconds % 60];
    return t(h ? 'lengthHours' : m ? 'lengthMinutes' : 'lengthSeconds', { h, m, s });
}

/** In the interface's language; the year is only said when it is not this one. */
export function formatDate(value: string) {
    const date = new Date(value);
    return Number.isNaN(date.valueOf())
        ? value
        : new Intl.DateTimeFormat(currentLocale(), {
            year: date.getFullYear() === new Date().getFullYear() ? undefined : 'numeric',
            month: 'short',
            day: 'numeric',
            hour: '2-digit',
            minute: '2-digit',
            second: '2-digit',
        }).format(date);
}
