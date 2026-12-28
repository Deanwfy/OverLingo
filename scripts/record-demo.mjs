#!/usr/bin/env node
// Produces every screenshot and recording the README and the site use, from the browser
// preview, so they all come from the same UI and can be regenerated after a UI change.
//
//   node scripts/record-demo.mjs [--lang en|zh] [--fps 12]
//
// Serves the preview with Vite, drives headless Chrome over the DevTools protocol, and
// lets the mock backend play its demo scenes on stage.html, which lays the subtitle box
// and its control windows out as the app does. Needs Chrome, ffmpeg, cwebp and img2webp.
//
// For the site, once in each of its languages (docs/assets/<clip>-<en|zh>.mp4, with the
// last frame beside it as .webp):
//   watching   a video in the other language, subtitled for the visitor
//   meeting    a two-way call
//   packs      a language pack downloading in the main window
//   services   the online services' pages
//   history    saved sessions being opened
// and docs/assets/social.png, the 1280x640 card for link previews.
//
// For the README, in --lang (.github/assets/):
//   demo.webp  the two-way meeting, the subtitle box alone on a transparent ground
//   overlay-merged.png, overlay-settings.png, main-translators.png, main-history.png

import { spawn } from "node:child_process";
import { mkdirSync, readdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { launch, sleep } from "./demo/browser.mjs";
import { languageName } from "../src/core/languages.js";
import { CARD, deskStage, MAIN, MAIN_SMALL, mainStage, overlayStage, PANEL, socialCard } from "./demo/stages.mjs";

const args = Object.fromEntries(
    process.argv.slice(2).map((a, i, all) => (a.startsWith("--") ? [a.slice(2), all[i + 1]] : [])).filter((p) => p.length),
);
const lang = args.lang ?? "en";
const fps = Number(args.fps ?? 12);
const SLOWDOWN = 4; // the page runs at 1/4 speed while frames are captured; timing is scaled back on encode
const POINTER_FPS = 24; // a moving pointer needs more frames than text that is being typed
const LIMIT = 5 * 60000; // no recording takes this long to capture; one that does is stuck

const root = resolve(fileURLToPath(import.meta.url), "../..");
const docs = (name) => join(root, "docs/assets", name);
const github = (name) => join(root, ".github/assets", name);

const { work, origin, send, evaluate, waitFor, screenshot, speak, open, stop } = await launch(root);

// While frames are taken the page runs slowly: the demo through `?speed`, CSS through this.
const slowMotion = (on) => send("Animation.setPlaybackRate", { playbackRate: on ? 1 / SLOWDOWN : 1 });
/** A wait as long as the viewer will see it. */
const beat = (ms) => sleep(ms * SLOWDOWN);

/** Frames of the page until `until` settles, timed as the viewer will see them. */
async function capture(name, until, { rate = fps, lossless = false } = {}) {
    let over = false;
    const failed = until.then(() => (over = true)).then(() => null, (error) => error);
    const interval = (1000 / rate) * SLOWDOWN;
    const frames = [];
    const started = Date.now();
    while (true) {
        const slot = Date.now();
        if (slot - started > LIMIT) throw new Error(`${name} is still going after ${LIMIT / 60000} minutes`);
        // Read before the frame is taken, so the last frame shows the page as it ended.
        const last = over;
        const file = join(work, `${name}-${String(frames.length).padStart(4, "0")}.${lossless ? "png" : "jpg"}`);
        await screenshot(file, { lossless });
        frames.push({ file, t: (slot - started) / SLOWDOWN });
        if (last) break;
        const spent = Date.now() - slot;
        if (spent < interval) await sleep(interval - spent);
    }
    const error = await failed;
    if (error) throw error;
    console.log(`${name}: ${frames.length} frames, ${(frames.at(-1).t / 1000).toFixed(1)}s`);
    return { name, frames, rate };
}

// When each scene's session starts, in local time: the demo keeps its own clock from there,
// so the dates the history shows are the same in every recording.
const STARTS = { meeting: "2026-03-12T10:05", video: "2026-03-12T10:07" };

// Overlay pages. The saved config is dropped first so one scene's layout cannot leak into
// the next; saved sessions are kept, the history wants them.
async function openOverlay(stage, { scene = "meeting", speed, layout }) {
    await evaluate(`localStorage.removeItem("overlingo-config"); true`);
    await open({ ...stage, url: `${origin}/stage.html?autostart&scene=${scene}&at=${STARTS[scene]}&speed=${speed}${layout ? `&layout=${layout}` : ""}` });
}
const demoFinished = () => waitFor(`document.documentElement.dataset.demoFinished === "true"`, 240000);
// Stopping makes the mock save the session, the way the app does.
const stopDemo = () => evaluate(`document.querySelector(".translation-switch .stop").click(); true`);

/** A demo scene from its first word to its last. */
async function recordScene(name, scene, stage, options) {
    await slowMotion(true);
    await openOverlay(stage, { scene, speed: 1 / SLOWDOWN });
    const clip = await capture(name, demoFinished(), options);
    await slowMotion(false);
    return clip;
}

// The pointer the main window's recordings carry, with the real mouse under it so that
// what it rests on shows its hover. The click itself is the element's own: a real press
// sent while frames are being taken is lost, or never answered.
const at = (find) => evaluate(`(() => { const box = (${find}).getBoundingClientRect(); return { x: box.left + box.width / 2, y: box.top + box.height / 2 }; })()`);
const movePointer = ({ x, y }, glide) => evaluate(`(() => {
    const pointer = document.getElementById("pointer");
    if (!${glide}) pointer.style.transition = "none";
    pointer.style.transform = "translate(${x}px, ${y}px)";
    if (!${glide}) { pointer.getBoundingClientRect(); pointer.style.transition = ""; }
    return true;
})()`);
const hover = ({ x, y }) => send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
const press = (on) => evaluate(`document.getElementById("pointer").classList.toggle("pressed", ${on}); true`);
async function park(find) {
    const spot = await at(find);
    await movePointer(spot, false);
    await hover(spot);
}
async function click(find) {
    const spot = await at(find);
    await movePointer(spot, true);
    await beat(760);
    await hover(spot);
    await beat(220);
    await press(true);
    await beat(110);
    await evaluate(`(${find}).click(); true`);
    await press(false);
}

const openMain = async (stage) => {
    await open({ ...stage, url: `${origin}/index.html` });
    await waitFor(`!!document.querySelector(".app-shell")`);
};
const service = (name) => `[...document.querySelectorAll(".service-list button")].find((b) => b.textContent.includes("${name}"))`;
const session = (index) => `document.querySelectorAll(".history-item")[${index}]`;
const openHistory = async () => {
    await evaluate(`document.querySelectorAll(".primary-navigation button")[1].click(); true`);
    await waitFor(`!!${session(0)}`);
    await evaluate(`${session(0)}.click(); true`);
    await waitFor(`!!document.querySelector(".history-detail h2")`);
};
/** A recording of the main window: `prepare` runs unseen, `act` is what the viewer watches. */
async function recordMain(name, prepare, act) {
    await openMain(mainStage(MAIN_SMALL, { framed: false, pointer: true }));
    await prepare();
    // From here the mock's own waits stretch as well.
    await evaluate(`history.replaceState(null, "", "?speed=${1 / SLOWDOWN}"); true`);
    await slowMotion(true);
    const clip = await capture(name, act(), { rate: POINTER_FPS });
    await slowMotion(false);
    return clip;
}

// A language pack's row, found by the name the app gives the language.
const packRow = (code, ui) => `[...document.querySelectorAll("li.row")].find((row) => row.querySelector(".row-label")?.textContent.trim() === "${languageName(code, ui === "zh" ? "zh-Hans" : "en")}")`;

await open({ url: `${origin}/stage.html`, width: 100, height: 100 });
await evaluate(`localStorage.clear(); true`);
await waitFor(`document.getElementById("toolbar").offsetHeight > 0`);
const toolbar = await evaluate(`document.getElementById("toolbar").offsetHeight`);

// The README's overlay pictures, the box alone. The recording carries a drop shadow
// because it floats over the page; the stills sit in its flow and are captured without one.
await speak(lang);
const readme = await recordScene("readme", "meeting", overlayStage({ toolbar, shadow: true }), { lossless: true });

await openOverlay(overlayStage({ toolbar }), { speed: 4, layout: "merged" });
await demoFinished();
await screenshot(github("overlay-merged.png"));

// The settings panel rests on the toolbar, above the box: leave it room, then cut the
// picture where the panel starts.
const ROOM = 480;
await openOverlay(overlayStage({ toolbar, headroom: ROOM }), { speed: 4 });
await demoFinished();
await evaluate(`document.querySelector("#toolbar button[aria-expanded]").click(); true`);
await waitFor(`!document.getElementById("panel").hidden`);
await sleep(600);
const panelTop = await evaluate(`Math.floor(document.getElementById("panel").getBoundingClientRect().top) - 8`);
await screenshot(github("overlay-settings.png"), { clip: { x: 0, y: panelTop, width: PANEL.width, height: PANEL.height + toolbar + ROOM - panelTop } });

const card = join(work, "social.html");
writeFileSync(card, socialCard(lang, join(root, "docs/icon.svg")));
await open({ url: "file://" + card, ...CARD, scale: 1 });
await screenshot(docs("social.png"));

// The site's clips, in each of its languages. Each language starts from nothing, plays
// both scenes and stops them, which saves the two sessions its history shows.
const clips = [];
for (const ui of ["en", "zh"]) {
    const spoken = ui === "zh" ? "en" : "zh";
    await speak(ui);
    await open({ url: `${origin}/stage.html`, width: 100, height: 100 });
    await evaluate(`localStorage.clear(); true`);

    clips.push(await recordScene(`meeting-${ui}`, "meeting", deskStage("meeting", { spoken, ui })));
    await stopDemo();
    clips.push(await recordScene(`watching-${ui}`, "video", deskStage("video", { spoken, ui })));
    await stopDemo();

    clips.push(await recordMain(`packs-${ui}`, async () => {
        // The preview's half-installed pack is for trying that state out, not for show.
        await evaluate(`${packRow("pt", ui)}.querySelector("button.danger").click(); true`);
        await waitFor(`!!document.querySelector("dialog.confirm-dialog button[value=confirm]")`);
        await evaluate(`document.querySelector("dialog.confirm-dialog button[value=confirm]").click(); true`);
        await waitFor(`!${packRow("pt", ui)}.querySelector("button.danger")`);
        await sleep(5000);
        await park(`${packRow("fr", ui)}.querySelector(".row-label")`);
    }, async () => {
        await beat(500);
        await click(`${packRow("fr", ui)}.querySelector("button")`);
        await waitFor(`(() => { const row = ${packRow("fr", ui)}; return !row.querySelector("progress, .pack-stage") && !!row.querySelector("button.danger"); })()`, 120000);
        await beat(2400);
    }));

    clips.push(await recordMain(`services-${ui}`, async () => {
        await evaluate(`${service("OpenAI")}.click(); true`);
        await park(service("OpenAI"));
    }, async () => {
        await beat(900);
        for (const name of ["Qwen", "Soniox", "OpenAI"]) {
            await click(service(name));
            await beat(1500);
        }
    }));

    clips.push(await recordMain(`history-${ui}`, async () => {
        await openHistory();
        await park(session(0));
    }, async () => {
        await beat(1400);
        await click(session(1));
        await beat(3000);
        await click(session(0));
        await beat(1800);
    }));

    // The README's main window stills come from its own language's pass.
    if (ui !== lang) continue;
    await openMain(mainStage(MAIN));
    await evaluate(`${service("Qwen")}.click(); true`);
    await sleep(300);
    await screenshot(github("main-translators.png"));

    await openMain(mainStage(MAIN));
    await openHistory();
    await sleep(300);
    console.log("history:", await evaluate(`[...document.querySelectorAll(".history-item")].map((n) => n.innerText.replace(/\\n/g, " · ")).join(" | ")`));
    await screenshot(github("main-history.png"));
}
await stop();

const run = (command, commandArgs) =>
    new Promise((ok, reject) => {
        const child = spawn(command, commandArgs, { stdio: ["ignore", "ignore", "inherit"] });
        child.on("exit", (code) => (code === 0 ? ok() : reject(new Error(`${command} exited ${code}`))));
    });
const frameInput = ({ name, frames, rate }) => {
    const list = frames
        .map((f, i) => {
            const next = frames[i + 1]?.t ?? f.t + 1000 / rate;
            return `file '${f.file}'\nduration ${((next - f.t) / 1000).toFixed(3)}`;
        })
        .join("\n");
    const framesTxt = join(work, `${name}.txt`);
    writeFileSync(framesTxt, list + `\nfile '${frames.at(-1).file}'\n`);
    return ["-y", "-loglevel", "error", "-f", "concat", "-safe", "0", "-i", framesTxt];
};
// Chrome's JPEG frames are full range; browsers only agree on video that is limited range
// and says so, or light greys burn out to white.
const VIDEO_COLOUR = "scale=in_range=full:in_color_matrix=bt601:out_range=tv:out_color_matrix=bt709,format=yuv420p";
const BT709 = ["-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"];
for (const clip of clips) {
    await run("ffmpeg", [...frameInput(clip), "-vf", `fps=${clip.rate},${VIDEO_COLOUR}`, "-c:v", "libx264", "-preset", "slow", "-crf", "24", ...BT709, "-movflags", "+faststart", docs(`${clip.name}.mp4`)]);
    await run("cwebp", ["-quiet", "-q", "86", clip.frames.at(-1).file, "-o", docs(`${clip.name}.webp`)]);
}
// WebP frames come from the lossless captures, not a video stream, so unchanged pixels
// really are unchanged and the encoder can skip them.
const webpFrames = join(work, "webp");
mkdirSync(webpFrames);
await run("ffmpeg", [...frameInput(readme), "-vf", `fps=${readme.rate}`, join(webpFrames, "f%04d.png")]);
const files = readdirSync(webpFrames).sort().map((f) => join(webpFrames, f));
await run("img2webp", ["-loop", "0", "-min_size", "-lossy", "-q", "75", "-m", "4", "-d", String(Math.round(1000 / fps)), ...files, "-o", github("demo.webp")]);
process.exit(0);
