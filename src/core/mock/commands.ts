import { DEFAULT_UPDATE_STATUS } from '../../app/defaults';
import type { Commands, UpdateStatus } from '../../app/types';
import type { AutostartStatus } from '../runtime';
import { keysChanged } from './controller';
import { maskedKeys, setKey } from './keys';
import {
    deleteSessions,
    exportSessions,
    listSessions,
    readSession,
    renameSession,
} from './sessions';

const handlers: { [K in keyof Commands]: (args: Commands[K]['args']) => Commands[K]['result'] } = {
    get_credential_status: maskedKeys,
    set_provider_credential: ({ provider, secret }) => {
        const keys = setKey(provider, secret);
        keysChanged();
        return keys;
    },
    list_sessions: listSessions,
    read_session: ({ id }) => readSession(id),
    rename_session: ({ id, title }) => {
        renameSession(id, title);
        return null;
    },
    export_sessions: ({ ids, format, mode, labels }) => {
        exportSessions(ids, format, mode, labels);
        return true;
    },
    delete_sessions: ({ ids }) => {
        deleteSessions(ids);
        return null;
    },
    test_connection: () => 'ok',
};

export async function invoke<K extends keyof Commands>(command: K, args: Commands[K]['args']) {
    return handlers[command](args);
}

export async function getAutostartStatus(): Promise<AutostartStatus> {
    return localStorage.getItem('overlingo-autostart') === 'true' ? 'enabled' : 'disabled';
}

export async function setAutostartEnabled(enabled: boolean) {
    localStorage.setItem('overlingo-autostart', String(enabled));
    return getAutostartStatus();
}

// The browser preview has nothing to update.
export async function getUpdateStatus(): Promise<UpdateStatus> {
    return { ...DEFAULT_UPDATE_STATUS, currentVersion: '0.0.0-preview' };
}
