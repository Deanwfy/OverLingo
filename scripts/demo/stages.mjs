// What the recordings are staged with: the CSS, elements and scripts laid over the preview's
// pages, and the size of the page each one needs. A stage is { width, height, css, html?, script? }.

// The subtitle box and, where it floats over a transparent page, the room its shadow needs.
export const PANEL = { width: 760, height: 250 };
const SHADOW = { css: "0 12px 32px rgba(0, 0, 0, .22)", top: 40, side: 50, bottom: 70 };
const TOOLBAR_SHADOW = "0 6px 16px rgba(0, 0, 0, .22)";
export const MAIN = { width: 980, height: 650 };
// The smallest the main window goes, so its text stays readable on the site.
export const MAIN_SMALL = { width: 820, height: 620 };

// The icon's colours, as docs/site.css names them.
const INDIGO = "#4056c9";
const MINT = "#86e4b0";
const MINT_INK = "#24418f";
const PAPER = "#f7f8ff";
const INK = "#1a1d3a";
const FONT = `-apple-system, BlinkMacSystemFont, "SF Pro Text", "PingFang SC", sans-serif`;
const TRAFFIC_LIGHTS = `content: ""; position: absolute; width: 12px; height: 12px; border-radius: 50%;
        background: #ff5f57; box-shadow: 20px 0 0 #febc2e, 40px 0 0 #28c840;`;

const overlayCss = ({ shadow, pad }) => `
    /* base.css clips html, body, and #overlay; the shadow has to escape the panel box. */
    html, body, #overlay { overflow: visible !important; }
    body { padding: ${pad.top}px ${pad.side}px ${pad.bottom}px !important; }
    .overlay-shell { box-shadow: ${shadow ? SHADOW.css : "none"}; }
    .overlay-chrome nav, .overlay-panel { box-shadow: ${shadow ? TOOLBAR_SHADOW : "none"}; }
    .overlay-reveal { opacity: 1 !important; transform: none !important; }
`;

/** The subtitle box alone on a transparent page, with the toolbar above it. */
export function overlayStage({ toolbar, shadow = false, headroom = 0 }) {
    const pad = shadow ? { ...SHADOW } : { top: 0, side: 0, bottom: 0 };
    pad.top += toolbar + headroom;
    return {
        width: PANEL.width + 2 * pad.side,
        height: PANEL.height + pad.top + pad.bottom,
        css: overlayCss({ shadow, pad }),
    };
}

// What the other side of each desk scene shows, by the language spoken there.
const VIDEO = {
    en: { title: "Launch event", eyebrow: "What’s new", headline: "Three new<br>features" },
    zh: { title: "新品发布会", eyebrow: "新品发布", headline: "三个<br>新功能" },
};
const CALL = {
    title: { en: "Weekly sync", zh: "周会" },
    self: { en: "You", zh: "我" },
    other: { en: { name: "Alex", initial: "A" }, zh: { name: "小林", initial: "林" } },
};

const DESK = { width: 1120, window: { left: 110, top: 34, width: 900, height: 500 } };

const deskCss = `
    #desk {
        position: fixed; inset: 0; z-index: -1; overflow: hidden; color: #fff;
        font-family: ${FONT};
        background:
            radial-gradient(46% 60% at 96% 104%, rgba(134, 228, 176, .42), transparent 70%),
            radial-gradient(120% 100% at 10% 0%, #5468dc 0%, ${INDIGO} 46%, #2c3a9e 100%);
    }
    #desk p { margin: 0; }
    .window {
        position: absolute; left: ${DESK.window.left}px; top: ${DESK.window.top}px;
        width: ${DESK.window.width}px; height: ${DESK.window.height}px;
        border-radius: 14px; overflow: hidden; background: #15172b;
        box-shadow: 0 28px 64px rgba(10, 14, 50, .5), 0 0 0 1px rgba(255, 255, 255, .1);
    }
    .window .bar {
        position: relative; height: 40px; display: flex; align-items: center; justify-content: center;
        background: #22254a; color: #b9bdd8; font-size: 13px; font-weight: 600;
    }
    .window .bar::before { ${TRAFFIC_LIGHTS} left: 16px; top: 14px; }
    .face { position: relative; border-radius: 50%; background: #343a72; overflow: hidden; }
    .face::before, .face::after { content: ""; position: absolute; left: 50%; transform: translateX(-50%); background: #c3caf8; }
    .face::before { top: 22%; width: 34%; height: 34%; border-radius: 50%; }
    .face::after { top: 64%; width: 70%; height: 60%; border-radius: 50% 50% 0 0; }
    /* Whoever is speaking gets a ring. */
    .voice { transition: box-shadow .25s; }

    .picture { position: absolute; inset: 40px 0 0; background: radial-gradient(90% 130% at 18% 0%, #3146b8 0%, ${INK} 72%); }
    .slide { position: absolute; left: 72px; top: 60px; }
    .slide .eyebrow { font-size: 15px; font-weight: 700; letter-spacing: .14em; text-transform: uppercase; color: ${MINT}; }
    .slide .headline { margin-top: 16px; font-size: 68px; line-height: 1.06; font-weight: 800; letter-spacing: -.02em; }
    .slide .points { margin-top: 36px; display: flex; gap: 12px; }
    .slide .points i {
        width: 52px; height: 52px; border-radius: 16px; display: grid; place-items: center;
        background: rgba(255, 255, 255, .12); font-style: normal; font-size: 21px; font-weight: 700;
    }
    .slide .points i:first-child { background: ${MINT}; color: ${INK}; }
    .presenter { position: absolute; right: 56px; top: 52px; width: 150px; height: 150px; border: 4px solid #22254a; }
    [data-speaking="0"] .presenter { box-shadow: 0 0 0 5px ${MINT}; }

    .tiles { position: absolute; inset: 40px 0 0; padding: 14px; display: flex; gap: 14px; }
    .tile { flex: 1; border-radius: 12px; background: #22254a; display: flex; flex-direction: column; align-items: center; padding-top: 56px; gap: 18px; }
    .tile .face { width: 124px; height: 124px; display: grid; place-items: center; font-size: 46px; font-weight: 700; }
    .tile:first-child .face { background: #a3acf5; color: ${INK}; }
    .tile:first-child .face::before, .tile:first-child .face::after { content: none; }
    .tile:last-child .face { background: #2f7f61; }
    .tile:last-child .face::before, .tile:last-child .face::after { background: ${MINT}; }
    .tile p { font-size: 16px; font-weight: 600; color: #dfe2f6; }
    [data-speaking="0"] .tile:first-child .face, [data-speaking="1"] .tile:last-child .face { box-shadow: 0 0 0 6px rgba(255, 255, 255, .85); }
`;

// The side whose words are arriving is the one speaking: its ring lights while the
// original line grows. The pauses are the demo's, so they stretch with `?speed`.
const speakingScript = `
    const desk = document.getElementById("desk");
    const slow = 1 / (Number(new URLSearchParams(location.search).get("speed")) || 1);
    let quiet = 0;
    new MutationObserver((changes) => {
        for (const change of changes) {
            const at = change.target.nodeType === 1 ? change.target : change.target.parentElement;
            const line = at?.closest(".overlay-turn p");
            if (!line) continue;
            const routes = [...document.querySelectorAll(".overlay-route")];
            desk.dataset.speaking = routes.indexOf(line.closest(".overlay-route"));
            clearTimeout(quiet);
            quiet = setTimeout(() => delete desk.dataset.speaking, 420 * slow);
        }
    }).observe(document.getElementById("overlay"), { subtree: true, childList: true, characterData: true });
`;

/**
 * The subtitle box where it is used: over a window on a desk. `scene` is the demo scene,
 * `spoken` the language of the other side, `ui` the viewer's.
 */
export function deskStage(scene, { spoken, ui }) {
    // The box hangs over the window's lower edge.
    const top = DESK.window.top + DESK.window.height - 136;
    const side = (DESK.width - PANEL.width) / 2;
    const bottom = 44;
    const video = VIDEO[spoken];
    const other = CALL.other[spoken];
    return {
        width: DESK.width,
        height: top + PANEL.height + bottom,
        css: overlayCss({ shadow: true, pad: { top, side, bottom } }) + deskCss,
        html: scene === "video"
            ? `<div id="desk"><div class="window">
                <p class="bar">${video.title}</p>
                <div class="picture">
                    <div class="slide">
                        <p class="eyebrow">${video.eyebrow}</p>
                        <p class="headline">${video.headline}</p>
                        <p class="points"><i>1</i><i>2</i><i>3</i></p>
                    </div>
                    <div class="face voice presenter"></div>
                </div>
            </div></div>`
            : `<div id="desk"><div class="window">
                <p class="bar">${CALL.title[ui]}</p>
                <div class="tiles">
                    <div class="tile"><div class="face voice">${other.initial}</div><p>${other.name}</p></div>
                    <div class="tile"><div class="face voice"></div><p>${CALL.self[ui]}</p></div>
                </div>
            </div></div>`,
        script: speakingScript,
    };
}

// Chrome draws no pointer in a capture, so the recordings carry one of their own.
const POINTER = {
    css: `
        #pointer {
            position: fixed; left: -2px; top: -2px; z-index: 99999; pointer-events: none;
            filter: drop-shadow(0 1px 2px rgba(0, 0, 0, .35));
            transition: transform .7s cubic-bezier(.4, 0, .2, 1);
        }
        #pointer path { transform-origin: 2px 2px; transition: transform .12s; }
        #pointer.pressed path { transform: scale(.82); }
    `,
    html: `<svg id="pointer" width="22" height="30" viewBox="0 0 22 30"><path d="M2 2v22l5.6-5.2 3.7 8.4 3.6-1.6-3.7-8.3H19z" fill="#111" stroke="#fff" stroke-width="1.6" stroke-linejoin="round"/></svg>`,
};

/**
 * The main window with its traffic lights. `framed` rounds it and cuts the corners out,
 * for a picture that stands alone; otherwise the page that shows it rounds it.
 */
export function mainStage({ width, height }, { framed = true, pointer = false } = {}) {
    return {
        width,
        height,
        css: `
            ${framed
                ? "html, body { background: transparent !important; } .app-shell { background: var(--ground); border-radius: 16px; overflow: hidden; border: 1px solid rgba(0, 0, 0, .12); }"
                : ".app-shell { background: var(--ground); }"}
            .traffic-light-space { position: relative; width: 56px; }
            .traffic-light-space::before { ${TRAFFIC_LIGHTS} left: 0; top: 50%; transform: translateY(-50%); }
            ${pointer ? POINTER.css : ""}
        `,
        html: pointer ? POINTER.html : "",
    };
}

// The social card: the site's first screen, which is the app icon at full size. The mint
// bubble is the product's one line heard in another language, the white one its subtitle.
const SOCIAL = {
    en: { heard: "实时双向翻译字幕", subtitle: "Live two-way<br>translation overlay", size: 88 },
    zh: { heard: "Live two-way translation overlay", subtitle: "实时双向<br>翻译字幕", size: 108 },
};
export const CARD = { width: 1280, height: 640 };
export const socialCard = (lang, icon) => {
    const { heard, subtitle, size } = SOCIAL[lang];
    return `<!doctype html><meta charset="utf-8">
<style>
  html, body { margin: 0; width: ${CARD.width}px; height: ${CARD.height}px; overflow: hidden; }
  body { position: relative; background: ${INDIGO}; color: #fff;
    font-family: ${FONT}; }
  p { margin: 0; }
  .brand { position: absolute; left: 64px; top: 40px; display: flex; align-items: center; gap: 16px; font-size: 40px; font-weight: 700; }
  .brand img { width: 56px; height: 56px; }
  .heard, .subtitle { position: absolute; box-sizing: border-box; border-radius: 64px; font-weight: 700; }
  .heard { left: 64px; top: 136px; width: 840px; height: 250px; padding: 40px 52px; background: ${MINT}; color: ${MINT_INK}; font-size: 44px; font-weight: 600; }
  .subtitle { left: 224px; top: 286px; width: 992px; height: 306px; padding: 0 60px; display: flex; align-items: center;
    background: ${PAPER}; color: ${INK}; font-size: ${size}px; line-height: 1.08; letter-spacing: -.02em; }
</style>
<p class="brand"><img src="file://${icon}">OverLingo</p>
<p class="heard">${heard}</p>
<p class="subtitle"><span>${subtitle}</span></p>`;
};
