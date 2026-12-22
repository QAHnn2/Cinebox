import { getCurrentWindow } from "@tauri-apps/api/window";

/** 是否运行在 Tauri 外壳中（浏览器里跑 `pnpm dev:web` 时为 false） */
export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export const isMac = typeof navigator !== "undefined" && /Mac/i.test(navigator.platform);

export const appWindow = {
  minimize: () => (isTauri ? getCurrentWindow().minimize() : Promise.resolve()),
  toggleMaximize: () => (isTauri ? getCurrentWindow().toggleMaximize() : Promise.resolve()),
  close: () => (isTauri ? getCurrentWindow().close() : Promise.resolve(window.close())),
  isMaximized: () => (isTauri ? getCurrentWindow().isMaximized() : Promise.resolve(false)),
  onResized: (cb: () => void) => (isTauri ? getCurrentWindow().onResized(cb) : Promise.resolve(() => {})),
  /** 真正的窗口全屏（Tauri）；浏览器开发模式下由调用方退回 HTML 全屏 */
  setFullscreen: (full: boolean) =>
    isTauri ? getCurrentWindow().setFullscreen(full) : Promise.resolve(),
  isFullscreen: () =>
    isTauri ? getCurrentWindow().isFullscreen() : Promise.resolve(!!document.fullscreenElement),
  /** 窗口创建时是隐藏的，首帧渲染后再显示，避免白屏 */
  show: () => (isTauri ? getCurrentWindow().show() : Promise.resolve()),
};
