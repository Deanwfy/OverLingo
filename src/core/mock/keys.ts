import type { ControllerSnapshot, MaskedKeys } from '../../app/types';
import { engine, providers } from '../translators.js';
import { readJson, writeJson } from './storage';

const STORE = 'overlingo-credentials';
const DEMO_KEY = 'sk-d•••••demo';

// Every provider the catalog knows starts out with a key, so the preview shows them all
// in use; clearing one is the only way to see the other state.
export function maskedKeys(): MaskedKeys {
    const stored = readJson<Record<string, unknown>>(STORE);
    const keyed = (providers() as string[]).filter(provider => engine(provider)?.key);
    return Object.fromEntries(keyed.map((provider) => {
        const key = stored?.[provider];
        // Anything but a string was never set, or was left by an older preview.
        return [provider, typeof key === 'string' ? key : DEMO_KEY];
    }));
}

export function setKey(provider: string, secret: string): MaskedKeys {
    const keys = { ...maskedKeys(), [provider]: secret.trim() ? DEMO_KEY : '' };
    writeJson(STORE, keys);
    return keys;
}

/** Ready exactly while it has a key; what else an engine needs is the backend's rule. */
export function readyEngines(): ControllerSnapshot['readyEngines'] {
    return Object.fromEntries(
        Object.entries(maskedKeys()).map(([provider, key]) => [provider, Boolean(key)]),
    );
}
