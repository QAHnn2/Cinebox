import { Button, cn, ConfirmDialog, Dialog, formatBytes, Input, toast } from "@cinebox/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  CheckCircle2,
  Eye,
  EyeOff,
  HardDrive,
  KeyRound,
  Loader2,
  LockKeyhole,
  RefreshCw,
  ShieldCheck,
  Trash2,
  Unlock,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { rpc } from "../api/client";
import type { BitLockerDisk, BitLockerUnlockResult } from "../api/types";
import { useBitLocker } from "../stores/bitlocker";

export function BitLockerDialog() {
  const qc = useQueryClient();
  const hideSettings = useBitLocker((s) => s.hideSettings);
  const [selected, setSelected] = useState<string | null>(null);
  const [password, setPassword] = useState("");
  const [showPw, setShowPw] = useState(false);
  const [autoUnlock, setAutoUnlock] = useState(false);
  const [busy, setBusy] = useState<"save" | "unlock" | "delete" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const itemRefs = useRef<Record<string, HTMLButtonElement | null>>({});

  const disksQuery = useQuery({
    queryKey: ["bitlocker", "disks"],
    queryFn: () => rpc<{ disks: BitLockerDisk[]; supported: boolean }>("bitlocker.disks"),
    refetchInterval: 5000,
  });
  const disks = disksQuery.data?.disks ?? [];
  const supported = disksQuery.data?.supported ?? true;
  const sel = disks.find((d) => d.drive === selected);

  useEffect(() => {
    if (!selected || !disks.some((d) => d.drive === selected)) {
      const next =
        disks.find((d) => d.configured && d.autoUnlock && d.locked) ??
        disks.find((d) => d.configured) ??
        disks.find((d) => d.locked) ??
        disks[0];
      setSelected(next?.drive ?? null);
    }
  }, [disks, selected]);

  useEffect(() => {
    if (selected) itemRefs.current[selected]?.scrollIntoView({ block: "nearest" });
  }, [selected, disks.length]);

  useEffect(() => {
    setPassword("");
    setShowPw(false);
    setError(null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selected]);

  useEffect(() => {
    setAutoUnlock(sel?.autoUnlock ?? false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selected, sel?.autoUnlock]);

  const refresh = () => qc.invalidateQueries({ queryKey: ["bitlocker", "disks"] });

  const save = async () => {
    if (!sel || busy) return;
    setBusy("save");
    setError(null);
    try {
      await rpc("bitlocker.save", {
        drive: sel.drive,
        autoUnlock,
        password: password.length > 0 ? password : null,
      });
      setPassword("");
      toast(`已保存磁盘 ${sel.drive} 的 BitLocker 配置`);
      await refresh();
    } catch (e) {
      const msg = (e as Error).message;
      setError(msg);
      toast.error(msg);
    } finally {
      setBusy(null);
    }
  };

  const remove = async () => {
    if (!sel || busy) return;
    setBusy("delete");
    setError(null);
    try {
      await rpc("bitlocker.delete", { drive: sel.drive });
      setPassword("");
      toast(`已移除磁盘 ${sel.drive} 的配置与保存的密码`);
      await refresh();
    } catch (e) {
      const msg = (e as Error).message;
      setError(msg);
      toast.error(msg);
    } finally {
      setBusy(null);
    }
  };

  const unlockNow = async () => {
    if (!sel || busy) return;
    setBusy("unlock");
    setError(null);
    try {
      const r = await rpc<BitLockerUnlockResult>("bitlocker.unlock", { drives: [sel.drive] });
      qc.invalidateQueries({ predicate: (q) => q.queryKey[0] !== "settings" });
      await refresh();
      if (r.failed.length > 0) {
        const msg = r.failed.map((f) => `${f.drive}：${f.message}`).join("；");
        setError(msg);
        toast.error(`解锁失败：${msg}`);
      } else {
        toast(`磁盘 ${sel.drive} 已解锁`);
      }
    } catch (e) {
      const msg = (e as Error).message;
      setError(msg);
      toast.error(msg);
    } finally {
      setBusy(null);
    }
  };

  const totalText = sel
    ? sel.totalBytes != null
      ? `${formatBytes(sel.totalBytes)}${sel.accessible && sel.freeBytes != null ? ` · 可用 ${formatBytes(sel.freeBytes)}` : ""}`
      : "锁定中无法读取容量"
    : "";

  const busyLabel = busy === "save" ? "正在保存…" : busy === "unlock" ? "请在系统弹窗中确认…" : "正在移除…";

  return (
    <>
      <Dialog
        open
        onOpenChange={(o) => {
          if (!o && !busy) hideSettings();
        }}
        width={720}
        title="BitLocker 自动解锁"
        description="为磁盘保存解锁密码并开启自动解锁。系统巡检发现已配置的磁盘锁定时会先询问你，确认后才通过 Windows 权限确认（UAC）调用系统解锁进程。"
        footer={
          <>
            <Button variant="ghost" disabled={!!busy} onClick={hideSettings}>
              关闭
            </Button>
            {sel && (sel.configured || sel.hasPassword) && (
              <Button
                variant="ghost"
                disabled={!!busy}
                icon={<Trash2 />}
                onClick={() => setConfirmDelete(true)}
              >
                移除配置
              </Button>
            )}
            <Button
              variant="primary"
              disabled={!sel || !!busy || (password.length === 0 && !sel.hasPassword)}
              icon={busy === "save" ? <Loader2 className="animate-spin" /> : <CheckCircle2 />}
              onClick={() => void save()}
              title={password.length === 0 && !sel?.hasPassword ? "请先输入解锁密码" : undefined}
            >
              {busy === "save" ? busyLabel : "保存配置"}
            </Button>
          </>
        }
      >
        <div className="flex gap-4">
          {/* 磁盘列表 */}
          <div className="flex w-[230px] shrink-0 flex-col gap-1.5">
            <div className="flex items-center justify-between px-1 text-caption text-tertiary">
              <span>本机磁盘</span>
              <button
                type="button"
                aria-label="刷新磁盘列表"
                title="刷新磁盘列表"
                className="rounded-sm p-0.5 hover:bg-hover hover:text-primary"
                onClick={() => void refresh()}
              >
                <RefreshCw className={cn("size-3.5", disksQuery.isFetching && "animate-spin")} />
              </button>
            </div>
            <div className="flex max-h-[360px] flex-col gap-1 overflow-y-auto pr-0.5">
              {disks.map((d) => {
                const active = d.drive === selected;
                return (
                  <button
                    key={d.drive}
                    ref={(el) => {
                      itemRefs.current[d.drive] = el;
                    }}
                    type="button"
                    onClick={() => setSelected(d.drive)}
                    className={cn(
                      "flex items-start gap-2.5 rounded-lg border px-2.5 py-2 text-left transition-colors",
                      active
                        ? "border-accent/50 bg-accent-soft"
                        : "border-border-subtle bg-sunken/40 hover:border-border-strong hover:bg-hover",
                    )}
                  >
                    <span
                      className={cn(
                        "mt-0.5 flex size-7 shrink-0 items-center justify-center rounded-md border",
                        d.locked
                          ? "border-danger/30 bg-danger/10 text-danger"
                          : "border-success/25 bg-success/10 text-success",
                      )}
                    >
                      {d.locked ? <LockKeyhole className="size-3.5" /> : <HardDrive className="size-3.5" />}
                    </span>
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-1.5">
                        <span className="font-mono text-body font-semibold text-primary">{d.drive}</span>
                        <span className="truncate text-caption text-secondary">{d.label || (d.driveType === "removable" ? "可移动磁盘" : "本地磁盘")}</span>
                      </div>
                      <div className="mt-0.5 flex flex-wrap items-center gap-1">
                        <span className={cn("text-micro", d.locked ? "text-danger" : "text-success")}>
                          {d.locked ? "已锁定 / 不可访问" : "可访问"}
                        </span>
                        {d.autoUnlock && (
                          <span className="rounded-sm bg-accent/15 px-1 py-px text-micro font-medium text-accent">自动解锁</span>
                        )}
                        {d.configured && !d.autoUnlock && d.hasPassword && (
                          <span className="rounded-sm bg-active px-1 py-px text-micro text-secondary">已存密码</span>
                        )}
                      </div>
                    </div>
                  </button>
                );
              })}
              {disks.length === 0 && (
                <div className="rounded-lg border border-dashed border-border-subtle px-3 py-6 text-center text-caption text-tertiary">
                  {disksQuery.isLoading ? "正在读取磁盘…" : "未检测到本地磁盘"}
                </div>
              )}
            </div>
          </div>

          {/* 右侧配置 */}
          <div className="min-w-0 flex-1 rounded-lg border border-border-subtle bg-sunken/40 p-4">
            {!supported ? (
              <div className="text-body text-secondary">BitLocker 解锁仅支持 Windows 系统。</div>
            ) : !sel ? (
              <div className="flex h-full min-h-[220px] items-center justify-center text-body text-tertiary">
                选择左侧磁盘进行配置
              </div>
            ) : (
              <div className="flex flex-col gap-3.5">
                <div className="flex items-start justify-between gap-3">
                  <div className="min-w-0">
                    <div className="flex items-center gap-2">
                      <span className="font-mono text-title font-semibold text-primary">{sel.drive}</span>
                      <span className="truncate text-body text-secondary">
                        {sel.label || (sel.driveType === "removable" ? "可移动磁盘" : "本地磁盘")}
                      </span>
                    </div>
                    <div className="mt-1 text-caption text-tertiary">
                      {sel.filesystem ?? "—"} · {sel.driveType === "removable" ? "可移动磁盘" : "固定磁盘"} · {totalText}
                    </div>
                  </div>
                  <span
                    className={cn(
                      "inline-flex shrink-0 items-center gap-1.5 rounded-full border px-2 py-0.5 text-micro font-medium",
                      sel.locked
                        ? "border-danger/30 bg-danger/10 text-danger"
                        : "border-success/25 bg-success/10 text-success",
                    )}
                  >
                    <span className={cn("size-1.5 rounded-full", sel.locked ? "bg-danger" : "bg-success")} />
                    {sel.locked ? "已锁定" : "可访问"}
                  </span>
                </div>

                {sel.hasPassword && (
                  <div className="flex items-center gap-2 rounded-lg border border-success/25 bg-success/10 px-3 py-2 text-caption text-success">
                    <ShieldCheck className="size-4 shrink-0" />
                    已为磁盘 {sel.drive} 保存解锁密码（保存在 Windows 凭据管理器）。
                    {sel.locked && (
                      <button
                        type="button"
                        disabled={!!busy}
                        onClick={() => void unlockNow()}
                        className="ml-auto inline-flex shrink-0 items-center gap-1 rounded-md bg-success/15 px-2 py-1 font-medium hover:bg-success/25 disabled:opacity-50"
                      >
                        {busy === "unlock" ? <Loader2 className="size-3.5 animate-spin" /> : <Unlock className="size-3.5" />}
                        {busy === "unlock" ? "等待权限确认…" : "立即解锁…"}
                      </button>
                    )}
                  </div>
                )}

                {!sel.hasPassword && sel.locked && (
                  <div className="rounded-lg border border-danger/25 bg-danger/10 px-3 py-2 text-caption leading-relaxed text-danger">
                    此磁盘当前处于锁定 / 不可访问状态。请输入 BitLocker 解锁密码并保存，之后才能自动识别或在巡检时提醒解锁。
                  </div>
                )}

                <div className="flex flex-col gap-1.5">
                  <label className="flex items-center gap-1.5 text-caption font-medium text-secondary" htmlFor="bitlocker-password">
                    <KeyRound className="size-3.5" />
                    BitLocker 解锁密码
                    {sel.hasPassword && <span className="font-normal text-tertiary">（已保存，留空表示保持不变）</span>}
                  </label>
                  <Input
                    id="bitlocker-password"
                    type={showPw ? "text" : "password"}
                    autoComplete="new-password"
                    spellCheck={false}
                    value={password}
                    onChange={(e) => setPassword(e.target.value)}
                    placeholder={sel.hasPassword ? "已保存密码，留空则保持不变；输入新密码可替换" : "输入此磁盘的 BitLocker 解锁密码"}
                    prefix={<LockKeyhole />}
                    suffix={
                      <button
                        type="button"
                        aria-label={showPw ? "隐藏密码" : "显示密码"}
                        title={showPw ? "隐藏密码" : "显示密码"}
                        className="rounded-sm p-0.5 hover:bg-hover hover:text-primary"
                        onClick={() => setShowPw((v) => !v)}
                      >
                        {showPw ? <EyeOff className="size-4" /> : <Eye className="size-4" />}
                      </button>
                    }
                  />
                </div>

                <label className="flex cursor-pointer items-start gap-2.5 rounded-lg border border-border-subtle bg-raised/60 px-3 py-2.5">
                  <input
                    type="checkbox"
                    checked={autoUnlock}
                    onChange={(e) => setAutoUnlock(e.target.checked)}
                    className="mt-0.5 size-4 accent-[var(--accent)]"
                  />
                  <span className="min-w-0 flex-1">
                    <span className="block text-body text-primary">系统巡检发现此磁盘锁定时，提醒我自动解锁</span>
                    <span className="mt-0.5 block text-caption leading-relaxed text-tertiary">
                      每 5 秒巡检一次；发现已锁会弹窗询问，由你点击「确认解锁」后再弹出 Windows 权限确认（UAC），不会在后台静默解锁。
                    </span>
                  </span>
                </label>

                {error && (
                  <div className="rounded-lg border border-danger/30 bg-danger/10 px-3 py-2 text-caption leading-relaxed text-danger">
                    {error}
                  </div>
                )}

                <div className="text-micro leading-relaxed text-tertiary">
                  密码只保存在 Windows 凭据管理器，不会写入数据库或日志；「移除配置」会删除此磁盘保存的密码与自动解锁设置。
                </div>
              </div>
            )}
          </div>
        </div>
      </Dialog>
      <ConfirmDialog
        open={confirmDelete}
        onOpenChange={setConfirmDelete}
        title={`移除 ${sel?.drive ?? ""} 的 BitLocker 配置？`}
        description="将删除此磁盘保存的解锁密码并关闭自动解锁，之后巡检不会再提醒解锁该磁盘。"
        confirmLabel="移除配置"
        danger
        onConfirm={() => void remove()}
      />
    </>
  );
}