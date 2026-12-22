import { invoke } from "@tauri-apps/api/core";
import { isTauri } from "../lib/platform";

export interface NativePlayerStatus {
  active: boolean;
  timeMs: number;
  lengthMs: number;
  playing: boolean;
  state: number;
}

function requireTauri(): Promise<void> {
  return isTauri
    ? Promise.resolve()
    : Promise.reject(new Error("内置播放器仅支持桌面应用，请在设置中切换为系统默认或指定播放器"));
}

export const nativePlayer = {
  open(args: { path: string; startMs?: number | null; vlcPath?: string | null }): Promise<NativePlayerStatus> {
    return requireTauri().then(() =>
      invoke<NativePlayerStatus>("player_open", {
        path: args.path,
        startMs: args.startMs ?? null,
        vlcPath: args.vlcPath ?? null,
      }),
    );
  },
  setBounds(args: {
    x: number;
    y: number;
    w: number;
    h: number;
    visible: boolean;
    clipX?: number;
    clipY?: number;
    clipW?: number;
    clipH?: number;
  }): Promise<void> {
    return invoke("player_set_bounds", args);
  },
  close(): Promise<void> {
    return invoke("player_close");
  },
  status(): Promise<NativePlayerStatus> {
    return invoke<NativePlayerStatus>("player_status");
  },
  toggle(): Promise<boolean> {
    return invoke<boolean>("player_toggle");
  },
  seek(ms: number): Promise<void> {
    return invoke("player_seek", { ms });
  },
  setVolume(volume: number): Promise<void> {
    return invoke("player_set_volume", { volume });
  },
  checkVlc(vlcPath?: string | null): Promise<boolean> {
    if (!isTauri) return Promise.resolve(false);
    return invoke<boolean>("player_check_vlc", { vlcPath: vlcPath ?? null });
  },
  cursorPos(): Promise<[number, number]> {
    if (!isTauri) return Promise.resolve([0, 0]);
    return invoke<[number, number]>("cursor_pos");
  },
};