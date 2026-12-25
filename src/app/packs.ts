import type { EngineAssets } from './types';

type Status = NonNullable<EngineAssets['status']>;
/** The two halves of a pack, which download in different ways. */
export type PackPart = 'recognition' | 'translation';

/** Whether a language's translation is on the device. It is the system's, and removed there. */
export function translated(status: Status, language: string) {
    return status.translation[language] === 'installed';
}

/** Whether this app holds a language's recognition asset, which makes it the app's to remove. */
export function held(status: Status, language: string) {
    return status.recognition[language] === 'installed' && status.reserved.includes(language);
}

/** To the user a language is one pack: all of it is its recognition and its translation. */
export function whole(status: Status, language: string) {
    return status.recognition[language] === 'installed' && translated(status, language);
}

/**
 * What a pack still lacks that can be downloaded. A recognition asset neither this app
 * nor a translation language holds is not counted as there: it is one the app let go
 * that the system has yet to delete, or one the system keeps for itself, and asking for
 * it again is what makes it this app's.
 */
export function packNeeds(status: Status, language: string): PackPart[] {
    const adrift = status.recognition[language] === 'installed'
        && !held(status, language) && !translated(status, language);
    return (['recognition', 'translation'] as const)
        .filter(part => status[part][language] === 'downloadable' || (part === 'recognition' && adrift));
}

/** Whether all that is left of a language is translation the system is already downloading. */
export function arriving(assets: EngineAssets | undefined, language: string, needs: PackPart[]) {
    return sheetOnly(needs) && needs.length > 0 && Boolean(assets?.arriving.includes(language));
}

/** Whether all that is left to do is the system's sheet, which opens once at a time. */
export function sheetOnly(needs: PackPart[]) {
    return needs.every(part => part === 'translation');
}
