// The browser preview keeps everything the Rust side would persist in localStorage.

export function readJson<T>(key: string): T | null {
    try {
        return JSON.parse(localStorage.getItem(key) || 'null');
    } catch {
        return null;
    }
}

export function writeJson(key: string, value: unknown) {
    localStorage.setItem(key, JSON.stringify(value));
}
