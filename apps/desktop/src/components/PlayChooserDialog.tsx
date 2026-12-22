import { Clapperboard, Monitor, Play, X } from "lucide-react";
import { useEffect, useState } from "react";
import type { PlayOption } from "../api/types";
import { type PlayChoiceRequest, usePlayer } from "../stores/player";

/** 「每次询问」播放策略下的播放器选择弹窗 */
export function PlayChooserDialog() {
  const req = usePlayer((s) => s.chooseReq);
  if (!req) return null;
  return <Chooser key={req.id} req={req} />;
}

function Chooser({ req }: { req: PlayChoiceRequest }) {
  const closeChoose = usePlayer((s) => s.closeChoose);
  const [busy, setBusy] = useState<PlayOption["kind"] | null>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !busy) {
        e.preventDefault();
        e.stopPropagation();
        closeChoose();
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [busy, closeChoose]);

  const pick = async (kind: PlayOption["kind"]) => {
    if (busy) return;
    setBusy(kind);
    try {
      await req.onPick(kind);
    } finally {
      setBusy(null);
      closeChoose();
    }
  };

  const iconFor = (kind: PlayOption["kind"]) => {
    if (kind === "builtin") return <Clapperboard className="size-4" />;
    if (kind === "system") return <Monitor className="size-4" />;
    return <Play className="size-4 fill-current" />;
  };

  return (
    <div
      className="fixed inset-0 z-[90] flex items-center justify-center bg-black/60 p-4 backdrop-blur-sm"
      onClick={() => !busy && closeChoose()}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label="选择播放器"
        className="w-full max-w-sm overflow-hidden rounded-xl border border-border-subtle bg-overlay shadow-overlay"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-start justify-between gap-4 border-b border-border-subtle px-5 py-4">
          <div className="min-w-0">
            <div className="text-title">选择播放器</div>
            <div className="mt-0.5 truncate text-caption text-tertiary">播放《{req.title}》</div>
          </div>
          <button
            type="button"
            aria-label="关闭"
            disabled={!!busy}
            onClick={closeChoose}
            className="flex size-7 shrink-0 items-center justify-center rounded-md text-tertiary hover:bg-hover hover:text-primary disabled:opacity-40"
          >
            <X className="size-4" />
          </button>
        </div>
        <div className="flex flex-col gap-1.5 p-3">
          {req.options.map((opt) => (
            <button
              key={opt.kind}
              type="button"
              disabled={!!busy}
              onClick={() => pick(opt.kind)}
              className="flex items-center gap-3 rounded-lg border border-border-subtle bg-raised px-3.5 py-3 text-left transition-colors hover:border-accent/60 hover:bg-hover disabled:opacity-60"
            >
              <span className="flex size-9 shrink-0 items-center justify-center rounded-md bg-accent-soft text-accent">
                {iconFor(opt.kind)}
              </span>
              <span className="min-w-0 flex-1">
                <span className="block text-body font-medium">{opt.label}</span>
                <span className="block text-caption text-tertiary">{opt.description}</span>
              </span>
              {busy === opt.kind && <span className="shrink-0 text-caption text-accent">打开中…</span>}
            </button>
          ))}
        </div>
        <div className="border-t border-border-subtle px-5 py-3 text-caption text-tertiary">
          可在「设置 → 播放」中固定使用某个播放器，或保持「每次询问」。
        </div>
      </div>
    </div>
  );
}