import { Button, Dialog, Input, Spinner, toast } from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { rpc } from "../api/client";

interface PlanItem {
  fileId: number;
  from: string;
  to: string;
  skipped: boolean;
  reason: string | null;
}

const cleanBase = (s: string) =>
  s
    .replace(/[<>:"/\\|?*\u0000-\u001f]/g, " ")
    .replace(/\s+/g, " ")
    .trim()
    .replace(/[. ]+$/g, "");

const baseName = (p: string) => p.split(/[\\/]/).pop() ?? p;

/** 深度重命名：修改硬盘上视频文件的实际文件名，并同步更新数据库中的文件路径 */
export function DeepRenameDialog({ id, title, onClose }: { id: number; title: string; onClose: () => void }) {
  const qc = useQueryClient();
  const [base, setBase] = useState(() => cleanBase(title));
  const [preview, setPreview] = useState<PlanItem[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    const v = base.trim();
    if (!v) {
      setPreview(null);
      setError(null);
      return;
    }
    let cancelled = false;
    setLoading(true);
    const timer = setTimeout(() => {
      rpc<{ items: PlanItem[] }>("movies.renameFilesPreview", { id, base: v })
        .then((r) => {
          if (cancelled) return;
          setPreview(r.items);
          setError(null);
        })
        .catch((e) => {
          if (cancelled) return;
          setPreview(null);
          setError((e as Error).message);
        })
        .finally(() => {
          if (!cancelled) setLoading(false);
        });
    }, 200);
    return () => {
      cancelled = true;
      clearTimeout(timer);
      setLoading(false);
    };
  }, [id, base]);

  const changed = (preview ?? []).filter((p) => !p.skipped && p.from !== p.to);
  const skipped = (preview ?? []).filter((p) => p.skipped);
  const canRun = !busy && !!preview && !error && changed.length > 0;

  const run = async () => {
    if (!canRun) return;
    setBusy(true);
    try {
      const r = await rpc<{ renamed: number }>("movies.renameFiles", { id, base: base.trim() });
      qc.invalidateQueries();
      toast.success(`已深度重命名《${title}》`, { description: `硬盘上已重命名 ${r.renamed} 个文件，数据库路径已同步` });
      onClose();
    } catch (e) {
      toast.error((e as Error).message);
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      onOpenChange={(o) => {
        if (!o && !busy) onClose();
      }}
      width={600}
      title={`深度重命名《${title}》`}
      description="会直接修改硬盘上视频文件的实际文件名（保留扩展名），并同步更新数据库中的文件路径；不会转码或移动文件。"
      footer={
        <>
          <Button variant="ghost" disabled={busy} onClick={onClose}>
            取消
          </Button>
          <Button variant="primary" disabled={!canRun} onClick={run}>
            {busy ? "正在重命名…" : `确认重命名${changed.length > 0 ? `（${changed.length} 个文件）` : ""}`}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3 text-body">
        <div className="flex flex-col gap-1.5">
          <span className="text-caption text-secondary">目标文件名（不含扩展名）</span>
          <Input
            autoFocus
            value={base}
            disabled={busy}
            onChange={(e) => setBase(e.target.value)}
            placeholder="例如：阿甘正传 (1994)"
            onKeyDown={(e) => e.key === "Enter" && run()}
          />
        </div>

        {error ? (
          <div className="rounded-md border border-border-subtle bg-raised px-3 py-2 text-caption text-danger">{error}</div>
        ) : !preview ? (
          <div className="flex items-center gap-2 px-1 text-caption text-tertiary">
            {loading && <Spinner className="size-3.5" />}
            正在计算重命名预览…
          </div>
        ) : (
          <div className="flex flex-col gap-1.5">
            <div className="flex items-center justify-between text-caption text-secondary">
              <span>预览</span>
              {loading && <Spinner className="size-3.5" />}
            </div>
            <div className="max-h-64 divide-y divide-border-subtle overflow-auto rounded-lg border border-border-subtle bg-raised/70">
              {preview.map((p) => {
                const unchanged = !p.skipped && p.from === p.to;
                return (
                  <div key={p.fileId} className="flex flex-col gap-1 px-3 py-2" title={`原路径：${p.from}\n新路径：${p.to}`}>
                    <div className="break-all text-caption text-tertiary">{baseName(p.from)}</div>
                    {p.skipped ? (
                      <div className="text-caption text-warning">{p.reason ?? "已跳过"}</div>
                    ) : unchanged ? (
                      <div className="text-caption text-tertiary">文件名已相同，保持不变</div>
                    ) : (
                      <div className="break-all text-body font-medium text-primary">→ {baseName(p.to)}</div>
                    )}
                  </div>
                );
              })}
            </div>
            {skipped.length > 0 && (
              <p className="text-caption text-warning">有 {skipped.length} 个文件当前离线或不可访问，本次只会处理在线文件。</p>
            )}
            {changed.length === 0 && skipped.length === 0 && (
              <p className="text-caption text-tertiary">文件名没有变化，无需重命名。</p>
            )}
          </div>
        )}

        <p className="text-caption text-tertiary">
          如果目标名称已被其他文件占用，会自动追加序号（如「(2)」）避免覆盖；多版本或分段影片会保留版本 / CD 序号。
        </p>
      </div>
    </Dialog>
  );
}