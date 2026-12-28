// What scripts/record-demo.mjs asks of the preview through the page's address.
export const demoParams = () => new URLSearchParams(location.search);

// `?autostart` opens the overlay straight into the demo.
export const demoAutostart = () => demoParams().has('autostart');
// `?scene=video` plays a single-route scene; anything else is the two-way meeting.
export const demoScene = () => (demoParams().get('scene') === 'video' ? 'video' : 'meeting');
// `?layout=merged` shows both routes on one timeline for this load only.
export const demoLayout = () => (demoParams().get('layout') === 'merged' ? 'merged' : null);
// `?at=2026-03-12T10:05` starts the session then instead of now, so a recording dates the same.
export const demoStart = () => new Date(demoParams().get('at') ?? Date.now());

// `?speed=0.25` slows the demo so every frame can be captured; timing is scaled back on encode.
const demoSpeed = () => Number(demoParams().get('speed')) || 1;

/** A wait of the demo's own, stretched like everything else it does. */
export const demoDelay = (ms: number) => ms / demoSpeed();
