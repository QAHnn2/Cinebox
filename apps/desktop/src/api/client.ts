import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { isTauri } from "../lib/platform";

/*
 * 后端调用。桌面应用里走 Tauri IPC；`pnpm dev:web` 在浏览器里运行时走开发服务（apps/devserver）。
 * 两者调用的都是 cinebox-core 的 App::call，方法与参数完全一致。
 */

const DEV_SERVER = (import.meta.env.VITE_CBX_DEV_SERVER as string | undefined) ?? "http://127.0.0.1:7341";

export class ApiError extends Error {
  constructor(
    public code: string,
    message: string,
  ) {
    super(message);
  }
}

export async function rpc<T>(method: string, args?: unknown): Promise<T> {
  if (isTauri) {
    try {
      return await invoke<T>("rpc", { method, args: args ?? null });
    } catch (e) {
      const err = e as { code?: string; message?: string };
      throw new ApiError(err.code ?? "internal", err.message ?? String(e));
    }
  }
  const res = await fetch(`${DEV_SERVER}/rpc/${method}`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(args ?? null),
  });
  if (!res.ok) {
    const body = await res.json().catch(() => ({ code: "internal", message: res.statusText }));
    throw new ApiError(body.code, body.message);
  }
  return res.json() as Promise<T>;
}

/** 图片地址。width 会被后端向上取整到 200 / 400 / 800 / 1280 / 1920 */
export function imageUrl(id: number, width?: number): string {
  const size = width ? `w${width}` : "orig";
  if (isTauri) return `http://cbx.localhost/img/${id}/${size}`;
  return `${DEV_SERVER}/img/${id}/${size}`;
}

/** 高光预览片段地址（后端缓存的小段 MP4，支持 Range） */
export function clipUrl(name: string): string {
  if (isTauri) return `http://cbx.localhost/clip/${name}`;
  return `${DEV_SERVER}/clip/${name}`;
}

export type BackendEvent = { event: string; payload: unknown };

/** 订阅后端事件（扫描进度、库变化）。返回取消订阅函数。 */
export function onBackendEvent(cb: (e: BackendEvent) => void): () => void {
  if (isTauri) {
    const un = listen<BackendEvent>("cbx:event", (e) => cb(e.payload));
    return () => {
      un.then((f) => f());
    };
  }
  const es = new EventSource(`${DEV_SERVER}/events`);
  es.onmessage = (m) => {
    try {
      cb(JSON.parse(m.data));
    } catch {
      /* 忽略格式错误的事件 */
    }
  };
  return () => es.close();
}

/** 选择文件夹。浏览器里没有原生对话框，退回到手动输入路径。 */
export async function pickFolders(): Promise<string[] | null> {
  if (isTauri) {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const r = await open({ directory: true, multiple: true, title: "选择存放电影的文件夹" });
    if (!r) return null;
    return Array.isArray(r) ? r : [r];
  }
  return null;
}

/** 选择单个文件夹（如媒体库中的子文件夹）。浏览器里返回 null，由调用方退回到手动输入。 */
export async function pickFolder(defaultPath?: string, title = "选择文件夹"): Promise<string | null> {
  if (!isTauri) return null;
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await open({ directory: true, multiple: false, title, defaultPath });
  return typeof r === "string" ? r : null;
}

/** 更换数据目录（仅桌面应用）。成功后应用会自动重启。 */
export async function setDataDir(path: string): Promise<void> {
  if (!isTauri) throw new ApiError("invalid", "浏览器开发模式不支持更换数据目录");
  try {
    await invoke("set_data_dir", { path });
  } catch (e) {
    const err = e as { code?: string; message?: string };
    throw new ApiError(err.code ?? "internal", err.message ?? String(e));
  }
}

/** 选择一张图片文件（仅桌面应用） */
export async function pickImage(title = "选择图片"): Promise<string | null> {
  if (!isTauri) return null;
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await open({
    multiple: false,
    title,
    filters: [{ name: "图片", extensions: ["jpg", "jpeg", "png", "webp", "gif", "bmp"] }],
  });
  return typeof r === "string" ? r : null;
}
