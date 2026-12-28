// The browser the recordings are taken in: the preview served by Vite, driven in headless
// Chrome over the DevTools protocol.

import { spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const PORT = 1421; // not 1420, so a running `npm run dev` is left alone
const CHROME = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export async function launch(root) {
    const work = mkdtempSync(join(tmpdir(), "overlingo-demo-"));
    const children = [];
    const stop = () =>
        Promise.all(children.map((c) => new Promise((done) => (c.exitCode === null ? (c.once("exit", done), c.kill()) : done()))));
    process.on("exit", () => {
        children.forEach((c) => c.kill());
        rmSync(work, { recursive: true, force: true, maxRetries: 5 });
    });
    process.on("SIGINT", () => process.exit(130));
    process.on("SIGTERM", () => process.exit(143));

    const vite = spawn(join(root, "node_modules/.bin/vite"), ["--host", "127.0.0.1", "--port", String(PORT), "--strictPort"], {
        cwd: root,
        stdio: ["ignore", "ignore", "inherit"],
    });
    children.push(vite);
    const origin = `http://127.0.0.1:${PORT}`;
    for (let tries = 0; ; tries++) {
        try {
            if ((await fetch(origin + "/stage.html")).ok) break;
        } catch {}
        if (tries > 100) throw new Error("Vite did not start");
        await sleep(200);
    }

    const chrome = spawn(CHROME, [
        "--headless=new",
        "--disable-gpu",
        "--hide-scrollbars",
        "--remote-debugging-port=0",
        `--user-data-dir=${join(work, "profile")}`,
        "about:blank",
    ], { stdio: ["ignore", "ignore", "pipe"] });
    children.push(chrome);
    const wsUrl = await new Promise((resolveUrl, reject) => {
        let text = "";
        const read = (chunk) => {
            text += chunk;
            const m = text.match(/DevTools listening on (ws:\/\/\S+)/);
            if (!m) return;
            chrome.stderr.off("data", read).resume();
            resolveUrl(m[1]);
        };
        chrome.stderr.on("data", read);
        chrome.on("exit", (code) => reject(new Error(`Chrome exited early (${code})\n${text}`)));
    });
    const targets = await (await fetch(`http://127.0.0.1:${new URL(wsUrl).port}/json`)).json();
    const ws = new WebSocket(targets.find((t) => t.type === "page").webSocketDebuggerUrl);
    await new Promise((r) => ws.addEventListener("open", r));

    let nextId = 1;
    const pending = new Map();
    const events = new Map();
    ws.addEventListener("message", (e) => {
        const msg = JSON.parse(e.data);
        if (msg.id) {
            const { resolve: ok, reject } = pending.get(msg.id);
            pending.delete(msg.id);
            msg.error ? reject(new Error(msg.error.message)) : ok(msg.result);
        } else {
            events.get(msg.method)?.forEach((fn) => fn(msg.params));
        }
    });
    const send = (method, params = {}) =>
        new Promise((ok, reject) => {
            const id = nextId++;
            pending.set(id, { resolve: ok, reject });
            ws.send(JSON.stringify({ id, method, params }));
        });
    const once = (method) =>
        new Promise((ok) => {
            const fn = (p) => {
                events.get(method).delete(fn);
                ok(p);
            };
            (events.get(method) ?? events.set(method, new Set()).get(method)).add(fn);
        });
    const evaluate = async (expression) => {
        const { result, exceptionDetails } = await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true });
        if (exceptionDetails) throw new Error(`${exceptionDetails.exception?.description ?? exceptionDetails.text}\n  in: ${expression}`);
        return result.value;
    };
    const waitFor = async (expression, timeout = 20000) => {
        for (let waited = 0; waited < timeout; waited += 100) {
            if (await evaluate(expression)) return;
            await sleep(100);
        }
        throw new Error(`Timed out waiting for ${expression}`);
    };
    // Stills are PNG; a recording's frames are JPEG, which Chrome hands over several times faster.
    const screenshot = async (file, { clip, lossless = true } = {}) => {
        const { data } = await send("Page.captureScreenshot", {
            ...(lossless ? { format: "png" } : { format: "jpeg", quality: 94 }),
            fromSurface: true,
            ...(clip && { clip: { ...clip, scale: 1 } }),
        });
        writeFileSync(file, Buffer.from(data, "base64"));
    };

    await send("Page.enable");
    await send("Animation.enable");
    // The pages keep their html transparent, so with no default canvas colour the captures carry alpha.
    await send("Emulation.setDefaultBackgroundColorOverride", { color: { r: 0, g: 0, b: 0, a: 0 } });
    // The main window follows the system's appearance; the pictures are light whatever this Mac is set to.
    await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }] });

    // Chrome on macOS ignores --lang; the app reads navigator.languages and Intl's default
    // locale, which these two set. Pages loaded afterwards come up in that language.
    const { userAgent } = await send("Browser.getVersion");
    const speak = async (language) => {
        const locale = language === "zh" ? "zh-CN" : "en-US";
        await send("Emulation.setUserAgentOverride", { userAgent, acceptLanguage: `${locale},${language}` });
        await send("Emulation.setLocaleOverride", { locale });
    };

    // Opens a page at a window size, dressed with the CSS, elements and script a stage gives it.
    let staged = null;
    const open = async ({ url, width, height, css = "", html = "", script = "", scale = 2 }) => {
        if (staged) await send("Page.removeScriptToEvaluateOnNewDocument", { identifier: staged });
        staged = null;
        if (css || html || script) {
            ({ identifier: staged } = await send("Page.addScriptToEvaluateOnNewDocument", {
                source: `document.addEventListener("DOMContentLoaded", () => {
                    const style = document.createElement("style");
                    style.textContent = ${JSON.stringify(css)};
                    document.head.appendChild(style);
                    document.body.insertAdjacentHTML("beforeend", ${JSON.stringify(html)});
                    ${script}
                });`,
            }));
        }
        await send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: scale, mobile: false });
        const loaded = once("Page.loadEventFired");
        await send("Page.navigate", { url });
        await loaded;
        await sleep(300);
    };

    return { work, origin, send, evaluate, waitFor, screenshot, speak, open, stop: () => (ws.close(), stop()) };
}
