import type { Commands, ControllerAction, ControllerSnapshot, MainView, OverlayPanel, PacksWanted, PanelShown, UpdateStatus } from '../app/types';

export function invoke<K extends keyof Commands>(
    command: K,
    ...args: Commands[K]['args'] extends void ? [] : [Commands[K]['args']]
): Promise<Commands[K]['result']>;
export type Surface = 'main' | 'overlay' | 'toolbar' | 'panel';
export function subscribeController(
    surface: Surface,
    handler: (snapshot: ControllerSnapshot) => void,
): Promise<() => void>;
export function sendControllerAction(request: ControllerAction): Promise<void>;
export function showSettingsWindow(page?: MainView | null, packs?: PacksWanted | null): Promise<void>;
export function onMainPage(handler: (page: MainView, packs: PacksWanted | null) => void): Promise<() => void>;
export function onOverlayOutsideClick(handler: () => void): Promise<() => void>;
export function onOverlayPointerHover(handler: (hovering: boolean) => void): Promise<() => void>;
export function onOverlayPointerAt(
    handler: (point: [number, number] | null) => void,
): Promise<() => void>;
export function setOverlayInteractiveHeight(height: number): Promise<void>;
export function setOverlayPanel(panel: OverlayPanel | null): Promise<void>;
export function overlayPanelDrawn(
    drawn: { panel: OverlayPanel; width: number; height: number },
): Promise<PanelShown | null>;
export function overlayPanelPainted(generation: number): Promise<void>;
export function setOverlayChromeSize(size: { width: number; height: number }): Promise<void>;
export function dragOverlay(begin: boolean, edge?: string | null): Promise<void>;
export function onOverlayPanel(handler: (panel: OverlayPanel | null) => void): Promise<() => void>;
export function onOverlayCentred(handler: (centred: boolean) => void): Promise<() => void>;
export function setOverlayNoting(noting: boolean): Promise<void>;
export function onOverlayRecordClosed(handler: (saved: boolean) => void): Promise<() => void>;
export function dismissOverlayChrome(): Promise<void>;
export function openExternal(url: string): Promise<void>;
export const REPOSITORY_URL: string;
export type AutostartStatus = 'enabled' | 'disabled' | 'requiresApproval';
export function getAutostartStatus(): Promise<AutostartStatus>;
export function setAutostartEnabled(enabled: boolean): Promise<AutostartStatus>;
export function openAutostartSettings(): Promise<void>;
export function getUpdateStatus(): Promise<UpdateStatus>;
export function onUpdateStatus(handler: (status: UpdateStatus) => void): Promise<() => void>;
export function onUpdateFocus(handler: () => void): Promise<() => void>;
export function checkForUpdates(): Promise<void>;
export function setAutoCheckUpdates(enabled: boolean): Promise<void>;
export function downloadUpdate(): Promise<void>;
export function installUpdate(): Promise<void>;
