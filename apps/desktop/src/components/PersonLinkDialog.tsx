import { Button, CardFallback, Chip, cn, Dialog, Input, toast } from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { ArrowRight, Plus, Search } from "lucide-react";
import { useDeferredValue, useState } from "react";
import { imageUrl, rpc } from "../api/client";
import { useSearch } from "../api/hooks";
import type { PersonDetail, SearchHit } from "../api/types";

/*
 * 人物别名与关联。
 * - 别名：同一个人的其他写法（译名、本名、艺名），可搜索，扫描时 NFO 里出现这些名字会归到此人。
 * - 关联：把另一个人物条目合并进来（例如"巴斯特·基顿"与"Buster Keaton"），对方的作品、头像转到此人，
 *   对方的名字变成别名。
 */
export function PersonLinkDialog({ person: p, onClose }: { person: PersonDetail; onClose: () => void }) {
  const qc = useQueryClient();
  const navigate = useNavigate();
  const [alias, setAlias] = useState("");
  const [q, setQ] = useState(p.originalName && p.originalName !== p.name ? p.originalName : "");
  const deferred = useDeferredValue(q);
  const search = useSearch(deferred);
  const candidates = (search.data ?? []).filter((h) => h.entity === "person" && h.id !== p.id);
  const [picked, setPicked] = useState<SearchHit | null>(null);
  const [busy, setBusy] = useState(false);

  const refresh = () => {
    qc.invalidateQueries({ queryKey: ["people"] });
    qc.invalidateQueries({ queryKey: ["movies", "detail"] });
    qc.invalidateQueries({ queryKey: ["search"] });
  };

  const addAlias = async () => {
    const a = alias.trim();
    if (!a) return;
    try {
      await rpc("people.addAlias", { id: p.id, name: a });
      setAlias("");
      refresh();
    } catch (e) {
      toast.error((e as Error).message);
    }
  };
  const removeAlias = async (a: string) => {
    await rpc("people.removeAlias", { id: p.id, name: a }).catch((e) => toast.error((e as Error).message));
    refresh();
  };

  /** 合并：keep 为保留的一方（它的名字作为显示名） */
  const merge = async (keepId: number, dropId: number) => {
    setBusy(true);
    try {
      await rpc("people.merge", { targetId: keepId, sourceId: dropId });
      refresh();
      qc.invalidateQueries({ queryKey: ["movies"] });
      toast("已关联为同一人物");
      onClose();
      if (keepId !== p.id) navigate({ to: "/person/$id", params: { id: String(keepId) }, replace: true });
    } catch (e) {
      toast.error((e as Error).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={`别名与关联：${p.name}`} width={600}>
      <div className="flex flex-col gap-6 pb-2">
        <section className="flex flex-col gap-2">
          <h3 className="text-body font-medium">别名</h3>
          <p className="text-caption text-tertiary">
            同一个人的其他写法，例如英文名、本名或其他译名。可以用别名搜索到此人；扫描时遇到这些名字也会归到此人。
          </p>
          <div className="flex flex-wrap gap-1.5">
            {p.aliases.length === 0 && <span className="text-caption text-tertiary">还没有别名</span>}
            {p.aliases.map((a) => (
              <Chip key={a} onRemove={() => removeAlias(a)}>
                {a}
              </Chip>
            ))}
          </div>
          <div className="flex gap-2">
            <Input
              className="flex-1"
              value={alias}
              onChange={(e) => setAlias(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && addAlias()}
              placeholder="输入别名后回车"
            />
            <Button icon={<Plus />} onClick={addAlias} disabled={!alias.trim()}>
              添加
            </Button>
          </div>
        </section>

        <section className="flex flex-col gap-2">
          <h3 className="text-body font-medium">关联其他人物</h3>
          <p className="text-caption text-tertiary">
            如果片库里同一个人出现了两个条目，在这里把它们合并为一人。
          </p>
          <Input
            prefix={<Search />}
            value={q}
            onChange={(e) => setQ(e.target.value)}
            placeholder="搜索要关联的人物"
          />
          <div className="flex max-h-56 flex-col gap-0.5 overflow-y-auto">
            {candidates.map((h) => (
              <button
                key={h.id}
                type="button"
                onClick={() => setPicked(h)}
                className={cn(
                  "flex items-center gap-3 rounded-md px-2 py-1.5 text-left hover:bg-hover",
                  picked?.id === h.id && "bg-active",
                )}
              >
                <Avatar hit={h} />
                <span className="flex-1">
                  <span className="block text-body">{h.title}</span>
                  <span className="block text-caption text-tertiary">{h.subtitle}</span>
                </span>
              </button>
            ))}
            {deferred.trim() && !search.isFetching && candidates.length === 0 && (
              <span className="px-2 py-2 text-caption text-tertiary">没有找到其他人物</span>
            )}
          </div>
          {picked && (
            <div className="flex flex-col gap-3 rounded-lg border border-border-subtle bg-sunken p-3">
              <div className="flex items-center gap-2 text-body">
                <span className="font-medium">{picked.title}</span>
                <ArrowRight className="size-4 text-tertiary" />
                <span className="font-medium">{p.name}</span>
              </div>
              <p className="text-caption text-secondary">
                合并后两者的作品归到同一人物，未被保留的名字成为别名。此操作暂不能撤销。
              </p>
              <div className="flex gap-2">
                <Button variant="primary" disabled={busy} onClick={() => merge(p.id, picked.id)}>
                  保留“{p.name}”
                </Button>
                <Button variant="outline" disabled={busy} onClick={() => merge(picked.id, p.id)}>
                  保留“{picked.title}”
                </Button>
              </div>
            </div>
          )}
        </section>
      </div>
    </Dialog>
  );
}

function Avatar({ hit }: { hit: SearchHit }) {
  return (
    <span className="relative size-9 shrink-0 overflow-hidden rounded-full bg-raised">
      {hit.image ? (
        <img src={imageUrl(hit.image.id, 200)} alt="" className="size-full object-cover" />
      ) : (
        <CardFallback title={hit.title} variant="initials" />
      )}
    </span>
  );
}
