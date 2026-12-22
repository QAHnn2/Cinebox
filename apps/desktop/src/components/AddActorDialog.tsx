import { Button, CardFallback, cn, Dialog, Input, Spinner, toast } from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import { Search, UserPlus } from "lucide-react";
import { useDeferredValue, useState } from "react";
import { imageUrl, rpc } from "../api/client";
import { usePeople } from "../api/hooks";
import type { PersonCard } from "../api/types";

/**
 * 为影片添加演员：只能从片库中已存在的人物里搜索选择，不创建新人物。
 */
export function AddActorDialog({
  itemId,
  existingPersonIds,
  onClose,
}: {
  itemId: number;
  existingPersonIds: number[];
  onClose: () => void;
}) {
  const qc = useQueryClient();
  const [q, setQ] = useState("");
  const deferred = useDeferredValue(q);
  const search = usePeople(deferred);
  const [busyId, setBusyId] = useState<number | null>(null);
  const existing = new Set(existingPersonIds);
  const candidates = (search.data?.items ?? []).filter((p) => !existing.has(p.id));

  const add = async (p: PersonCard) => {
    setBusyId(p.id);
    try {
      await rpc("movies.addActor", { id: itemId, personId: p.id });
      qc.invalidateQueries({ queryKey: ["movies", "detail", itemId] });
      qc.invalidateQueries({ queryKey: ["movies"] });
      qc.invalidateQueries({ queryKey: ["people"] });
      qc.invalidateQueries({ queryKey: ["search"] });
      toast(`已将“${p.name}”添加为演员`);
      onClose();
    } catch (e) {
      toast.error((e as Error).message);
    } finally {
      setBusyId(null);
    }
  };

  return (
    <Dialog
      open
      onOpenChange={(o) => !o && busyId == null && onClose()}
      title="添加演员"
      description="从片库中已存在的演员里搜索并选择。不会创建新演员。"
      width={520}
      footer={
        <Button variant="ghost" onClick={onClose}>
          取消
        </Button>
      }
    >
      <div className="flex flex-col gap-3">
        <Input
          autoFocus
          prefix={<Search />}
          value={q}
          onChange={(e) => setQ(e.target.value)}
          placeholder="输入演员姓名、原名、别名或拼音搜索"
        />
        <div className="flex max-h-80 flex-col gap-0.5 overflow-y-auto">
          {search.isPending ? (
            <div className="flex items-center justify-center gap-2 py-8 text-body text-secondary">
              <Spinner /> 正在加载演员…
            </div>
          ) : candidates.length === 0 ? (
            <div className="px-2 py-8 text-center text-caption text-tertiary">
              {deferred.trim() ? "没有找到匹配的已存在演员" : "片库中还没有可选的其他演员"}
            </div>
          ) : (
            candidates.map((p) => (
              <button
                key={p.id}
                type="button"
                disabled={busyId != null}
                onClick={() => void add(p)}
                className={cn(
                  "flex items-center gap-3 rounded-md px-2 py-1.5 text-left hover:bg-hover disabled:opacity-60",
                )}
              >
                <span className="relative size-9 shrink-0 overflow-hidden rounded-full bg-raised">
                  {p.photo ? (
                    <img src={imageUrl(p.photo.id, 200)} alt="" className="size-full object-cover" />
                  ) : (
                    <CardFallback title={p.name} variant="initials" />
                  )}
                </span>
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-body">{p.name}</span>
                  <span className="block truncate text-caption text-tertiary">
                    {p.originalName && p.originalName !== p.name ? p.originalName : `${p.movieCount} 部作品`}
                  </span>
                </span>
                {busyId === p.id ? <Spinner /> : <UserPlus className="size-4 text-tertiary" />}
              </button>
            ))
          )}
        </div>
      </div>
    </Dialog>
  );
}