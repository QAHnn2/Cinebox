import { Button, Dialog, toast } from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import { HardDrive, Loader2, LockKeyhole, ShieldAlert, Unlock } from "lucide-react";
import { useEffect, useState } from "react";
import { rpc } from "../api/client";
import type { BitLockerUnlockResult } from "../api/types";
import { useBitLocker } from "../stores/bitlocker";

/** 巡检发现已配置自动解锁的磁盘处于锁定状态时，询问用户是否立即解锁 */
export function BitLockerUnlockPrompt() {
  const pending = useBitLocker((s) => s.pending);
  const settingsOpen = useBitLocker((s) => s.settingsOpen);
  const setPending = useBitLocker((s) => s.setPending);
  const setUnlocking = useBitLocker((s) => s.setUnlocking);
  const qc = useQueryClient();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setError(null);
  }, [pending.join(",")]);

  if (pending.length === 0 || settingsOpen) return null;

  const dismiss = async () => {
    if (busy) return;
    const list = pending;
    setPending([]);
    try {
      await rpc("bitlocker.dismiss", { drives: list });
    } catch {
      /* 忽略：下一轮巡检若仍锁定会重新提醒 */
    }
  };

  const unlock = async () => {
    if (busy) return;
    setBusy(true);
    setUnlocking(true);
    setError(null);
    try {
      const r = await rpc<BitLockerUnlockResult>("bitlocker.unlock", { drives: pending });
      const failedDrives = new Set(r.failed.map((f) => f.drive));
      const stillPending = pending.filter((d) => failedDrives.has(d));
      setPending(stillPending);
      qc.invalidateQueries({ predicate: (q) => q.queryKey[0] !== "settings" });
      if (r.failed.length > 0) {
        const msg = r.failed.map((f) => `${f.drive}：${f.message}`).join("；");
        setError(msg);
        toast.error(`部分磁盘解锁失败：${[...failedDrives].join("、")}`);
      } else {
        toast(`已解锁 ${r.unlocked.join("、") || "磁盘"}`);
      }
    } catch (e) {
      const msg = (e as Error).message;
      setError(msg);
      toast.error(msg);
      // 用户取消 UAC 或密码错误等情况：保持待解锁列表，便于重试或暂不解锁
    } finally {
      setUnlocking(false);
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      onOpenChange={(o) => {
        if (!o && !busy) void dismiss();
      }}
      width={460}
      title="解锁 BitLocker 磁盘？"
      description="系统巡检发现以下已配置自动解锁的磁盘当前处于锁定状态。"
      footer={
        <>
          <Button variant="ghost" disabled={busy} onClick={() => void dismiss()}>
            暂不解锁
          </Button>
          <Button
            variant="primary"
            disabled={busy}
            icon={busy ? <Loader2 className="animate-spin" /> : <Unlock />}
            onClick={() => void unlock()}
          >
            {busy ? "请在系统弹窗中确认…" : "确认解锁"}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <div className="flex flex-col gap-1.5">
          {pending.map((drive) => (
            <div
              key={drive}
              className="flex items-center gap-3 rounded-lg border border-border-subtle bg-sunken/60 px-3 py-2.5"
            >
              <span className="flex size-9 items-center justify-center rounded-lg border border-danger/30 bg-danger/10 text-danger">
                <LockKeyhole className="size-4" />
              </span>
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-1.5 text-body font-semibold text-primary">
                  <HardDrive className="size-3.5 text-tertiary" />
                  磁盘 {drive}
                </div>
                <div className="text-caption text-tertiary">BitLocker 已锁定，当前不可访问</div>
              </div>
              <span className="rounded-full border border-danger/30 bg-danger/10 px-2 py-0.5 text-micro font-medium text-danger">
                已锁定
              </span>
            </div>
          ))}
        </div>
        <div className="flex gap-2.5 rounded-lg border border-warning/25 bg-warning/10 px-3 py-2.5 text-caption leading-relaxed text-warning">
          <ShieldAlert className="mt-0.5 size-4 shrink-0" />
          <span>
            确认后会启动系统 BitLocker 解锁进程，Windows 将弹出权限确认（UAC），请点击「是」允许。解锁密码从
            Windows 凭据管理器读取，不会写入数据库或日志。
          </span>
        </div>
        {error && (
          <div className="rounded-lg border border-danger/30 bg-danger/10 px-3 py-2 text-caption leading-relaxed text-danger">
            {error}
          </div>
        )}
      </div>
    </Dialog>
  );
}