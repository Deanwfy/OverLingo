import { formatDuration } from '../../app/format';
import type {
    RouteId,
    SessionDetail,
    SessionExportMode,
    SessionSegment,
    SessionSummary,
} from '../../app/types';
import type { PreviewState } from './controller';
import { readJson, writeJson } from './storage';

const STORE = 'overlingo-sessions';

interface Segment extends SessionSegment {
    route_id: RouteId;
    engine?: string;
    source_lang?: string;
    target_lang?: string;
}

interface SessionRecord extends SessionSummary {
    schema_version: number;
    ended_at: string;
    engine: string;
    source_lang: string;
    target_lang: string;
    routes: Array<Record<string, string>>;
    chunks: Array<{ started_at: string; ended_at: string; segments: Segment[] }>;
}

interface StoredSession extends SessionDetail {
    json: SessionRecord;
    md: string;
}

const stored = () => readJson<Record<string, StoredSession>>(STORE) || {};

function find(id: string, sessions = stored()) {
    const session = sessions[id];
    if (!session) throw new Error('Session not found');
    return session;
}

export function listSessions(): SessionSummary[] {
    return Object.values(stored())
        .map(({ json }) => ({
            id: json.id,
            title: json.title,
            created_at: json.created_at,
            duration_sec: json.duration_sec,
        }))
        .sort((a, b) => b.created_at.localeCompare(a.created_at));
}

export function readSession(id: string): SessionDetail {
    return find(id);
}

export function renameSession(id: string, title: string) {
    const sessions = stored();
    const session = find(id, sessions);
    session.json.title = title;
    session.md = renderMarkdown(session.json, 'both');
    writeJson(STORE, sessions);
}

export function exportSession(id: string, mode: SessionExportMode, labels: Record<string, string>) {
    const { json } = find(id);
    downloadFile(`${json.title}.txt`, renderTranscript(json, mode, labels));
}

export function deleteSessions(ids: string[]) {
    const sessions = stored();
    for (const id of ids) delete sessions[id];
    writeJson(STORE, sessions);
}

// Writes what the Rust side would after a stop: the session JSON and its Markdown twin.
export function saveSession(state: PreviewState, title: string | null) {
    const turns = Object.values(state.routes)
        .flatMap(route => route.turns)
        .sort((a, b) => a.elapsed - b.elapsed);
    if (!turns.length) return;
    const started = state.startedAt || new Date().toISOString();
    // Counted from the start by the session's own clock, as the Rust journal stamps it.
    const now = new Date(Date.parse(started) + state.elapsedSeconds * 1000).toISOString();
    const routes = Object.entries(state.routes)
        .filter(([, route]) => route.config.enabled !== false)
        .map(([id, route]) => ({
            id,
            input: route.config.input,
            engine: route.config.engine,
            model: route.config.model,
            source_lang: route.config.sourceLanguage,
            target_lang: route.config.targetLanguage,
        }));
    const json: SessionRecord = {
        schema_version: 1,
        id: crypto.randomUUID(),
        created_at: started,
        ended_at: now,
        title: title || localTimestamp(started),
        engine: routes[0]?.engine ?? '',
        source_lang: routes[0]?.source_lang ?? '',
        target_lang: routes[0]?.target_lang ?? '',
        duration_sec: state.elapsedSeconds,
        routes,
        chunks: [{
            started_at: started,
            ended_at: now,
            segments: turns.map(turn => ({
                ts: formatDuration(turn.elapsed),
                src: turn.original,
                tgt: turn.translation,
                route_id: turn.routeId,
                engine: turn.engine,
                source_lang: turn.sourceLanguage,
                target_lang: turn.targetLanguage,
            })),
        }],
    };
    const sessions = stored();
    sessions[json.id] = { json, md: renderMarkdown(json, 'both') };
    writeJson(STORE, sessions);
}

function localTimestamp(iso: string) {
    const d = new Date(iso);
    const pad = (n: number) => String(n).padStart(2, '0');
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function renderMarkdown(data: SessionRecord, mode: SessionExportMode) {
    const lines = [`# ${data.title}`, '', data.created_at, ''];
    for (const segment of data.chunks.flatMap(chunk => chunk.segments)) {
        const source = mode === 'target' ? '' : segment.src;
        const target = mode === 'source' ? '' : segment.tgt;
        if (!source && !target) continue;
        lines.push(`## ${segment.ts} · ${segment.route_id}`, '');
        if (source) lines.push(`**${segment.source_lang}**  ${source}`);
        if (target) lines.push(`**${segment.target_lang}**  ${target}`);
        lines.push('');
    }
    return lines.join('\n');
}

function renderTranscript(data: SessionRecord, mode: SessionExportMode, labels: Record<string, string>) {
    const lines = [data.title, `${data.created_at} · ${formatDuration(data.duration_sec)}`, ''];
    for (const segment of data.chunks.flatMap(chunk => chunk.segments)) {
        const source = mode === 'target' ? '' : segment.src;
        const target = mode === 'source' ? '' : segment.tgt;
        if (!source && !target) continue;
        lines.push(`[${segment.ts}] ${labels[segment.route_id] || segment.route_id}`);
        if (source) lines.push(source);
        if (target) lines.push(target);
        lines.push('');
    }
    return lines.join('\n');
}

function downloadFile(name: string, content: string) {
    const url = URL.createObjectURL(new Blob([content], { type: 'text/markdown' }));
    const link = document.createElement('a');
    link.href = url;
    link.download = name;
    link.click();
    URL.revokeObjectURL(url);
}
