import { Button, ConfirmDialog, Dialog, IconButton, Input, Segmented, toast } from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import {
  Eye,
  EyeOff,
  Library,
  Loader2,
  Network,
  Pencil,
  Plug,
  RefreshCw,
  Server,
  Trash2,
  Unplug,
} from "lucide-react";
import { useState } from "react";
import { rpc } from "../api/client";
import { qk, useLibraries, useRemoteShares } from "../api/hooks";
import type { RemoteMountResult, RemoteShare } from "../api/types";

type ProtocolChoice = "smb" | "webdav-https" | "webdav-http";

interface RemoteShareFormProps {
  share?: RemoteShare;
  /** 连接成功后是否自动创建媒体库；默认 true */
  addLibraryByDefault?: boolean;
  /** 强制连接后创建媒体库（添加媒体库对话框中固定为 true） */
  forceAddLibrary?: boolean;
  submitLabel?: string;
  onLibraryCreated?: (libraryId: number) => void;
  onDone?: () => void;
}

/** 新建 / 编辑 SMB、WebDAV 网络共享。保存后立即尝试挂载盘符。 */
export function RemoteShareForm({
  share,
  addLibraryByDefault = true,
  forceAddLibrary = false,
  submitLabel,
  onLibraryCreated,
  onDone,
}: RemoteShareFormProps) {
  const qc = useQueryClient();
  const editing = Boolean(share);
  const [choice, setChoice] = useState<ProtocolChoice>(() => {
    if (!share || share.protocol === "smb") return "smb";
    return share.secure === false ? "webdav-http" : "webdav-https";
  });
  const [name, setName] = useState(share?.name ?? "");
  const [host, setHost] = useState(share?.host ?? "");
  const [path, setPath] = useState(share?.path ?? "");
  const [username, setUsername] = useState(share?.username ?? "");
  const [password, setPassword] = useState("");
  const [showPassword, setShowPassword] = useState(false);
  const [autoMount, setAutoMount] = useState(share?.autoMount ?? true);
  const [alsoLibrary, setAlsoLibrary] = useState(forceAddLibrary || addLibraryByDefault);
  const [busy, setBusy] = useState(false);
  const [phase, setPhase] = useState("");

  const protocol = choice === "smb" ? "smb" : "webdav";
  const secure = choice !== "webdav-http";

  const addShareToLibrary = async (
    saved: RemoteShare,
    mounted: RemoteMountResult,
    cb?: (id: number) => void,
  ) => {
    try {
      const { id } = await rpc<{ id: number }>("libraries.create", {
        name: saved.name || saved.host,
        folders: [mounted.root],
        network: true,
      });
      toast("已添加到媒体库", { description: "正在扫描共享中的影片。" });
      cb?.(id);
    } catch (e) {
      const msg = (e as Error).message;
      if (msg.includes("已在其他媒体库中")) {
        toast("共享已连接；该路径已在媒体库中，无需重复添加。");
        return;
      }
      throw e;
    }
  };

  const submit = async () => {
    if (!host.trim()) {
      toast.error(protocol === "smb" ? "请填写 SMB 服务器地址" : "请填写 WebDAV 地址");
      return;
    }
    setBusy(true);
    setPhase("正在保存配置…");
    try {
      const saved = await rpc<RemoteShare>("remote.save", {
        id: share?.id,
        protocol,
        name,
        host,
        port: null,
        path,
        username,
        password: password.trim() ? password : undefined,
        secure,
        autoMount,
      });
      await qc.invalidateQueries({ queryKey: qk.remotes });
      setPhase(
        protocol === "webdav"
          ? "正在请求系统授权并挂载 WebDAV（如弹出管理员确认请允许）…"
          : "正在挂载网络共享…",
      );
      const mounted = await rpc<RemoteMountResult>("remote.mount", { id: saved.id });
      await qc.invalidateQueries({ queryKey: qk.remotes });
      const shouldAdd = forceAddLibrary || alsoLibrary;
      if (shouldAdd) {
        await addShareToLibrary(saved, mounted, onLibraryCreated);
        await qc.invalidateQueries({ queryKey: qk.libraries });
      }
      toast("网络共享已连接", { description: `${saved.name || saved.target} → ${mounted.drive}` });
      onDone?.();
    } catch (e) {
      await qc.invalidateQueries({ queryKey: qk.remotes });
      toast.error((e as Error).message);
    } finally {
      setBusy(false);
      setPhase("");
    }
  };

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-col gap-1.5">
        <span className="text-caption text-secondary">协议</span>
        <Segmented<ProtocolChoice>
          value={choice}
          onValueChange={setChoice}
          options={[
            { value: "smb", label: "SMB 共享" },
            { value: "webdav-https", label: "WebDAV (HTTPS)" },
            { value: "webdav-http", label: "WebDAV (HTTP)" },
          ]}
        />
      </div>

      <label className="flex flex-col gap-1.5">
        <span className="text-caption text-secondary">名称（可选）</span>
        <Input
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder={protocol === "smb" ? "例如：NAS 电影" : "例如：NAS WebDAV"}
        />
      </label>

      {protocol === "smb" ? (
        <>
          <label className="flex flex-col gap-1.5">
            <span className="text-caption text-secondary">服务器地址</span>
            <Input
              value={host}
              onChange={(e) => setHost(e.target.value)}
              placeholder="192.168.1.10 或 \\192.168.1.10\movies"
              prefix={<Server />}
            />
          </label>
          <label className="flex flex-col gap-1.5">
            <span className="text-caption text-secondary">共享名 / 子目录</span>
            <Input
              value={path}
              onChange={(e) => setPath(e.target.value)}
              placeholder="movies 或 movies/4K（服务器地址已含共享名时可留空）"
            />
          </label>
        </>
      ) : (
        <>
          <label className="flex flex-col gap-1.5">
            <span className="text-caption text-secondary">WebDAV 地址</span>
            <Input
              value={host}
              onChange={(e) => setHost(e.target.value)}
              placeholder="nas.local:5006 或 https://nas.local:5006"
              prefix={<Server />}
            />
          </label>
          <label className="flex flex-col gap-1.5">
            <span className="text-caption text-secondary">路径（可选）</span>
            <Input value={path} onChange={(e) => setPath(e.target.value)} placeholder="/dav/movies" />
          </label>
          <div className="rounded-md border border-border-subtle bg-sunken/60 px-3 py-2 text-caption text-tertiary">
            WebDAV 通过 Windows WebClient 挂载。首次连接若服务未启动会弹出一次管理员授权； 如 NAS
            使用自签名证书，需要先在系统中信任该证书。HTTP 地址还需要在 Windows 注册表中允许基本认证，优先使用
            HTTPS。
          </div>
        </>
      )}

      <div className="grid grid-cols-2 gap-3">
        <label className="flex flex-col gap-1.5">
          <span className="text-caption text-secondary">用户名（可选）</span>
          <Input
            value={username}
            onChange={(e) => setUsername(e.target.value)}
            placeholder="可留空，或 domain\\user"
            autoComplete="off"
          />
        </label>
        <label className="flex flex-col gap-1.5">
          <span className="text-caption text-secondary">密码（可选）</span>
          <div className="flex items-center gap-1">
            <Input
              type={showPassword ? "text" : "password"}
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              placeholder={share?.hasPassword ? "留空则保持已保存的密码" : "无密码可留空"}
              autoComplete="new-password"
            />
            <IconButton
              label={showPassword ? "隐藏密码" : "显示密码"}
              size="sm"
              onClick={() => setShowPassword((v) => !v)}
            >
              {showPassword ? <EyeOff /> : <Eye />}
            </IconButton>
          </div>
        </label>
      </div>

      <div className="flex flex-col gap-2 rounded-md border border-border-subtle bg-sunken/50 px-3 py-2.5">
        <SwitchRow
          label="自动挂载"
          hint="启动 Cinebox 时自动连接，断线后每 60 秒重试"
          checked={autoMount}
          onChange={setAutoMount}
          disabled={busy}
        />
        {!forceAddLibrary && (
          <SwitchRow
            label="连接成功后添加为媒体库"
            hint={editing ? "已存在的同一文件夹不会重复创建" : "把挂载盘符根目录直接加入电影媒体库并开始扫描"}
            checked={alsoLibrary}
            onChange={setAlsoLibrary}
            disabled={busy}
          />
        )}
      </div>

      {busy && phase && (
        <div className="flex items-center gap-2 text-caption text-secondary">
          <Loader2 className="size-3.5 animate-spin" />
          {phase}
        </div>
      )}

      <div className="flex justify-end gap-2 pt-1">
        <Button variant="ghost" onClick={onDone} disabled={busy}>
          取消
        </Button>
        <Button variant="primary" onClick={submit} disabled={busy || !host.trim()}>
          {busy ? "正在连接…" : (submitLabel ?? (editing ? "保存并重新连接" : "保存并连接"))}
        </Button>
      </div>
    </div>
  );
}

function SwitchRow({
  label,
  hint,
  checked,
  onChange,
  disabled,
}: {
  label: string;
  hint?: string;
  checked: boolean;
  onChange: (v: boolean) => void;
  disabled?: boolean;
}) {
  return (
    <div className="flex items-center gap-3">
      <div className="min-w-0 flex-1">
        <div className="text-caption font-medium text-primary">{label}</div>
        {hint && <div className="text-micro text-tertiary">{hint}</div>}
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        aria-label={label}
        disabled={disabled}
        onClick={() => onChange(!checked)}
        className="flex h-7 shrink-0 items-center gap-2 rounded-md px-1 text-caption text-secondary hover:bg-hover disabled:opacity-50"
      >
        <span
          className={
            checked
              ? "relative h-4 w-7 rounded-full transition-colors bg-accent"
              : "relative h-4 w-7 rounded-full transition-colors bg-active"
          }
        >
          <span
            className={
              checked
                ? "absolute top-0.5 size-3 rounded-full bg-white transition-[left] left-3.5"
                : "absolute top-0.5 size-3 rounded-full bg-white transition-[left] left-0.5"
            }
          />
        </span>
      </button>
    </div>
  );
}

/** 设置页的「网络共享」区块：管理 SMB / WebDAV 配置与挂载。 */
export function RemoteSharesPanel() {
  const qc = useQueryClient();
  const navigate = useNavigate();
  const shares = useRemoteShares();
  const libs = useLibraries();
  const [dialogOpen, setDialogOpen] = useState(false);
  const [editing, setEditing] = useState<RemoteShare | null>(null);
  const [removing, setRemoving] = useState<RemoteShare | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);

  const mountedCount = shares.data?.filter((s) => s.mounted).length ?? 0;
  const libraryRoots = new Set((libs.data ?? []).flatMap((l) => l.folders.map((f) => f.path.toLowerCase())));

  const refresh = async () => {
    await Promise.all([
      qc.invalidateQueries({ queryKey: qk.remotes }),
      qc.invalidateQueries({ queryKey: qk.libraries }),
    ]);
  };

  const mount = async (s: RemoteShare) => {
    setBusyId(s.id);
    try {
      const res = await rpc<RemoteMountResult>("remote.mount", { id: s.id });
      toast("已连接", { description: `${s.name} → ${res.drive}` });
      await refresh();
    } catch (e) {
      toast.error((e as Error).message);
      await refresh();
    } finally {
      setBusyId(null);
    }
  };

  const unmount = async (s: RemoteShare) => {
    setBusyId(s.id);
    try {
      await rpc("remote.unmount", { id: s.id });
      toast(`已断开“${s.name}”`);
      await refresh();
    } catch (e) {
      toast.error((e as Error).message);
    } finally {
      setBusyId(null);
    }
  };

  const addToLibrary = async (s: RemoteShare) => {
    if (!s.root) return;
    setBusyId(s.id);
    try {
      const { id } = await rpc<{ id: number }>("libraries.create", {
        name: s.name || s.host,
        folders: [s.root],
        network: true,
      });
      toast("已添加到媒体库", { description: "正在扫描共享中的影片。" });
      await refresh();
      await navigate({ to: "/movies", search: { lib: id } });
    } catch (e) {
      const msg = (e as Error).message;
      if (msg.includes("已在其他媒体库中")) toast("该路径已在媒体库中");
      else toast.error(msg);
      await refresh();
    } finally {
      setBusyId(null);
    }
  };

  const remove = async () => {
    if (!removing) return;
    const s = removing;
    setRemoving(null);
    setBusyId(s.id);
    try {
      await rpc("remote.remove", { id: s.id });
      toast(`已删除“${s.name}”并断开连接`);
      await refresh();
    } catch (e) {
      toast.error((e as Error).message);
    } finally {
      setBusyId(null);
    }
  };

  return (
    <>
      <div className="flex flex-col gap-3">
        <div className="flex items-center gap-3 px-5 py-4">
          <div className="flex-1">
            <div className="flex items-center gap-2 text-body font-medium">
              <Network className="size-4 text-tertiary" />
              SMB / WebDAV 网络共享
              {shares.data && shares.data.length > 0 && (
                <span className="text-caption font-normal text-tertiary">
                  · {mountedCount}/{shares.data.length} 已连接
                </span>
              )}
            </div>
            <div className="mt-0.5 text-caption text-tertiary">
              支持局域网 SMB 共享与 WebDAV；密码保存在 Windows
              凭据管理器，挂载后可直接作为媒体库扫描、播放和刮削。
            </div>
          </div>
          <Button
            size="sm"
            variant="outline"
            icon={<Plug />}
            onClick={() => {
              setEditing(null);
              setDialogOpen(true);
            }}
          >
            添加网络共享
          </Button>
        </div>

        {shares.isLoading ? (
          <div className="px-5 py-4 text-caption text-tertiary">正在读取网络共享配置…</div>
        ) : !shares.data?.length ? (
          <div className="px-5 py-6 text-center text-caption text-tertiary">
            还没有配置网络共享。点击右上角「添加网络共享」连接 NAS 的 SMB 或 WebDAV 服务。
          </div>
        ) : (
          shares.data.map((s) => {
            const inLibrary = s.root ? libraryRoots.has(s.root.toLowerCase()) : false;
            const busy = busyId === s.id;
            return (
              <div key={s.id} className="flex items-start gap-3 px-5 py-4">
                <span
                  className={
                    s.mounted
                      ? "mt-1.5 size-1.5 shrink-0 rounded-full bg-success"
                      : "mt-1.5 size-1.5 shrink-0 rounded-full bg-danger"
                  }
                  title={s.mounted ? "已连接" : "未连接"}
                />
                <div className="flex min-w-0 flex-1 flex-col gap-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="text-body font-medium">{s.name}</span>
                    <span className="rounded bg-active/70 px-1.5 py-0.5 text-micro text-secondary">
                      {s.protocol === "smb" ? "SMB" : s.secure ? "WebDAV HTTPS" : "WebDAV HTTP"}
                    </span>
                    {s.drive && <span className="tabular text-caption text-secondary">盘符 {s.drive}</span>}
                    {s.mounted && !inLibrary && (
                      <span className="rounded bg-accent/15 px-1.5 py-0.5 text-micro text-accent">
                        未加入媒体库
                      </span>
                    )}
                  </div>
                  <div className="selectable truncate text-caption text-secondary" title={s.target}>
                    {s.target || `${s.host}${s.path ? ` / ${s.path}` : ""}`}
                  </div>
                  <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-micro text-tertiary">
                    {s.username ? <span>账号 {s.username}</span> : <span>匿名 / 当前 Windows 账号</span>}
                    {s.hasPassword && <span>已保存密码</span>}
                    <span>{s.autoMount ? "自动挂载" : "手动挂载"}</span>
                  </div>
                </div>
                <div className="flex shrink-0 items-center gap-1">
                  {busy ? (
                    <Loader2 className="mx-2 size-4 animate-spin text-tertiary" />
                  ) : s.mounted ? (
                    <>
                      {!inLibrary && (
                        <IconButton label="添加为媒体库" size="sm" onClick={() => addToLibrary(s)}>
                          <Library />
                        </IconButton>
                      )}
                      <IconButton label="重新连接" size="sm" onClick={() => mount(s)}>
                        <RefreshCw />
                      </IconButton>
                      <IconButton label="断开连接" size="sm" onClick={() => unmount(s)}>
                        <Unplug />
                      </IconButton>
                    </>
                  ) : (
                    <IconButton label="连接" size="sm" onClick={() => mount(s)}>
                      <Plug />
                    </IconButton>
                  )}
                  <IconButton
                    label="编辑"
                    size="sm"
                    onClick={() => {
                      setEditing(s);
                      setDialogOpen(true);
                    }}
                  >
                    <Pencil />
                  </IconButton>
                  <IconButton label="删除" size="sm" onClick={() => setRemoving(s)}>
                    <Trash2 />
                  </IconButton>
                </div>
              </div>
            );
          })
        )}
      </div>

      {dialogOpen && (
        <Dialog
          open
          onOpenChange={(o) => {
            if (!o) {
              setDialogOpen(false);
              setEditing(null);
            }
          }}
          title={editing ? "编辑网络共享" : "添加网络共享"}
          description="连接 NAS 或局域网共享。保存后会用 Windows 系统重定向器挂载到空闲盘符。"
          width={560}
        >
          <RemoteShareForm
            share={editing ?? undefined}
            onDone={() => {
              setDialogOpen(false);
              setEditing(null);
            }}
          />
        </Dialog>
      )}

      {removing && (
        <ConfirmDialog
          open
          onOpenChange={(o) => !o && setRemoving(null)}
          title={`删除网络共享“${removing.name}”？`}
          description={`将断开 ${removing.drive ?? "当前"} 映射并从 Cinebox 删除配置与保存的密码。不会删除远端文件，也不会删除已有的媒体库和影片记录。`}
          confirmLabel="删除并断开"
          onConfirm={remove}
        />
      )}
    </>
  );
}
