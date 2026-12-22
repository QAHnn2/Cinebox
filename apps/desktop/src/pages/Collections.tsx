import { Button, CollectionCard, cn, PersonCard, SearchField, Segmented, Skeleton, toast } from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useParams } from "@tanstack/react-router";
import { Heart, Layers, ListPlus, Pencil, Plus, Trash2, Users } from "lucide-react";
import { useEffect, useState } from "react";
import { rpc } from "../api/client";
import { useCollection, useCollections, usePeople } from "../api/hooks";
import { withUndo } from "../api/undo";
import { BatchBar, NewListDialog } from "../components/BatchBar";
import { EmptyState } from "../components/EmptyState";
import { MovieCardView } from "../components/MovieCard";
import { toImage, toPersonCardData } from "../lib/cards";
import { useSelection } from "../stores/selection";

export function Collections() {
  const [query, setQuery] = useState("");
  const [favOnly, setFavOnly] = useState(false);
  const q = useCollections(query, favOnly);
  const qc = useQueryClient();
  const [creating, setCreating] = useState(false);
  // 系列数量可能很多（几百个），一次渲染全部立体封面会拖慢页面：分批显示，优先保证首屏速度
  const PAGE = 48;
  const [limit, setLimit] = useState(PAGE);
  useEffect(() => {
    setLimit(PAGE);
  }, [query, favOnly]);
  const manual = q.data?.filter((c) => c.kind === "manual") ?? [];
  const franchise = q.data?.filter((c) => c.kind !== "manual") ?? [];
  const visibleManual = manual.slice(0, limit);
  const visibleFranchise = franchise.slice(0, Math.max(0, limit - visibleManual.length));
  const shown = visibleManual.length + visibleFranchise.length;
  const total = q.data?.length ?? 0;
  const searching = query.trim().length > 0 || favOnly;
  const toggleFavorite = (id: number, favorite: boolean) => {
    rpc("collections.setFavorite", { id, favorite })
      .then(() => qc.invalidateQueries({ queryKey: ["collections"] }))
      .catch((e) => toast.error((e as Error).message));
  };
  const grid = (list: NonNullable<typeof q.data>) => (
    <div
      className="grid gap-x-6 gap-y-8"
      style={{ gridTemplateColumns: "repeat(auto-fill, minmax(200px, 1fr))" }}
    >
      {list.map((c) => (
        <Link key={c.id} to="/collection/$id" params={{ id: String(c.id) }} className="outline-none">
          <CollectionCard
            tabIndex={-1}
            collection={{
              id: c.id,
              name: c.name,
              itemCount: c.itemCount,
              playedCount: c.playedCount,
              favorite: c.favorite,
              posters: c.posters.map((p) => toImage(p, 200)).filter((x) => x !== undefined),
            }}
            onAction={(action) => {
              if (action === "favorite") toggleFavorite(c.id, !c.favorite);
            }}
          />
        </Link>
      ))}
    </div>
  );
  return (
    <div className="flex flex-col gap-6 px-8 pt-6 pb-16">
      <div className="flex flex-wrap items-end gap-3">
        <h1 className="text-title-lg">系列与片单</h1>
        <div className="flex gap-3">
          {q.data && (
            <span className="tabular pb-1 text-body text-tertiary">
              {q.data.length} 个{shown < total ? ` · 已显示 ${shown}` : ""}
            </span>
          )}
        </div>
        <div className="ml-auto flex flex-wrap items-center gap-2">
          <SearchField
            value={query}
            onValueChange={setQuery}
            placeholder="搜索系列 / 片单名称"
            className="w-56"
          />
          <Segmented
            value={favOnly ? "favorite" : "all"}
            onValueChange={(v) => setFavOnly(v === "favorite")}
            options={[
              { value: "all", label: "全部" },
              { value: "favorite", label: "收藏" },
            ]}
          />
          <Button variant="outline" icon={<Plus />} onClick={() => setCreating(true)}>
            新建片单
          </Button>
        </div>
      </div>
      {q.isPending ? (
        <Skeleton className="h-72 w-52" />
      ) : !q.data?.length ? (
        searching ? (
          <EmptyState
            icon={<Layers />}
            title="没有匹配的系列或片单"
            description="试试其他名称、拼音，或切换为“全部”。"
          />
        ) : (
          <EmptyState
            icon={<Layers />}
            title="还没有系列或片单"
            description="NFO 中带 <set> 的影片会自动归入系列；也可以新建片单，自己整理影片清单。"
          />
        )
      ) : (
        <>
          {visibleManual.length > 0 && (
            <section className="flex flex-col gap-3">
              <h2 className="text-title">我的片单</h2>
              {grid(visibleManual)}
            </section>
          )}
          {visibleFranchise.length > 0 && (
            <section className="flex flex-col gap-3">
              <h2 className="text-title">系列</h2>
              {grid(visibleFranchise)}
            </section>
          )}
          {shown < total && (
            <div className="flex justify-center pt-2">
              <Button variant="outline" onClick={() => setLimit((n) => n + PAGE)}>
                加载更多（还剩 {total - shown} 个）
              </Button>
            </div>
          )}
        </>
      )}
      {creating && <NewListDialog ids={[]} onClose={() => setCreating(false)} />}
    </div>
  );
}

export function CollectionPage() {
  const { id } = useParams({ strict: false }) as { id: string };
  const q = useCollection(Number(id));
  const qc = useQueryClient();
  const navigate = useNavigate();
  const setOrder = useSelection((s) => s.setOrder);
  const clearSel = useSelection((s) => s.clear);
  useEffect(() => setOrder(q.data?.items.map((m) => m.id) ?? []), [q.data, setOrder]);
  // biome-ignore lint/correctness/useExhaustiveDependencies: 换页清空选择
  useEffect(() => clearSel(), [id, clearSel]);
  if (q.isPending) return <Skeleton className="m-8 h-10 w-64" />;
  if (!q.data) return <EmptyState icon={<Layers />} title="找不到这个系列" />;
  const c = q.data;
  const manual = c.kind === "manual";
  const played = c.items.filter((m) => m.played).length;
  const rename = async () => {
    const name = window.prompt("片单名称", c.name)?.trim();
    if (!name || name === c.name) return;
    await rpc("collections.rename", { id: c.id, name }).catch((e) => toast.error((e as Error).message));
    qc.invalidateQueries({ queryKey: ["collections"] });
  };
  const remove = () =>
    withUndo(qc, `已删除片单“${c.name}”`, () => rpc("collections.delete", { id: c.id })).then(() =>
      navigate({ to: "/collections", replace: true }),
    );
  const toggleFavorite = () =>
    rpc("collections.setFavorite", { id: c.id, favorite: !c.favorite })
      .then(() => qc.invalidateQueries({ queryKey: ["collections"] }))
      .catch((e) => toast.error((e as Error).message));
  return (
    <div className="flex flex-col gap-6 px-8 pt-8 pb-24">
      <div className="flex items-end gap-4">
        <div className="flex flex-col gap-2">
          <div className="text-caption tracking-wider text-tertiary uppercase">
            {manual ? "片单" : "系列"}
          </div>
          <h1 className="text-display tracking-tight">{c.name}</h1>
          <div className="tabular text-body text-secondary">
            {c.items.length} 部 · 看过 {played} 部
          </div>
          {c.overview && <p className="max-w-2xl pt-1 text-body text-secondary">{c.overview}</p>}
        </div>
        <div className="mb-1 ml-auto flex gap-2">
          <Button
            variant="ghost"
            icon={<Heart className={cn(c.favorite && "fill-accent text-accent")} />}
            onClick={toggleFavorite}
          >
            {c.favorite ? "已收藏" : "收藏"}
          </Button>
          {manual && (
            <>
              <Button variant="ghost" icon={<Pencil />} onClick={rename}>
                重命名
              </Button>
              <Button variant="ghost" icon={<Trash2 />} onClick={remove}>
                删除片单
              </Button>
            </>
          )}
        </div>
      </div>
      {c.items.length === 0 ? (
        <EmptyState
          icon={<ListPlus />}
          title="片单还是空的"
          description="在海报墙上按住 Ctrl 多选影片，或在影片上右键选择“加入片单”。"
        />
      ) : (
        <div
          className="grid gap-x-5 gap-y-7"
          style={{ gridTemplateColumns: "repeat(auto-fill, minmax(170px, 1fr))" }}
        >
          {c.items.map((m) => (
            <MovieCardView key={m.id} movie={m} width={190} selectable />
          ))}
        </div>
      )}
      <BatchBar collectionId={manual ? c.id : undefined} />
    </div>
  );
}

export function People() {
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<"all" | "photo" | "favorite">("all");
  const q = usePeople(query, filter === "favorite");
  const qc = useQueryClient();
  const baseItems = q.data?.items ?? [];
  const items = baseItems.filter((p) => filter !== "photo" || p.photo);
  const searching = query.trim().length > 0 || filter === "favorite";
  const toggleFavorite = (id: number, favorite: boolean) => {
    rpc("people.setFavorite", { id, favorite })
      .then(() => qc.invalidateQueries({ queryKey: ["people"] }))
      .catch((e) => toast.error((e as Error).message));
  };
  return (
    <div className="flex flex-col gap-6 px-8 pt-6 pb-16">
      <div className="flex flex-wrap items-end gap-3">
        <h1 className="text-title-lg">人物</h1>
        {q.data && (
          <span className="tabular pb-1 text-body text-tertiary">
            {(filter === "photo" ? items.length : q.data.total).toLocaleString()} 位
          </span>
        )}
        <div className="ml-auto flex flex-wrap items-center gap-2">
          <SearchField
            value={query}
            onValueChange={setQuery}
            placeholder="搜索演员姓名 / 拼音"
            className="w-56"
          />
          <Segmented
            value={filter}
            onValueChange={setFilter}
            options={[
              { value: "all", label: "全部" },
              { value: "favorite", label: "收藏" },
              { value: "photo", label: "有照片" },
            ]}
          />
        </div>
      </div>
      {q.isPending ? null : !items.length ? (
        searching ? (
          <EmptyState
            icon={<Users />}
            title="没有匹配的人物"
            description="试试其他姓名、拼音，或取消收藏筛选。"
          />
        ) : (
          <EmptyState
            icon={<Users />}
            title="还没有人物"
            description="影片 NFO 中的演员、导演和编剧会汇总在这里。"
          />
        )
      ) : (
        <div
          className="grid gap-x-5 gap-y-7"
          style={{ gridTemplateColumns: "repeat(auto-fill, minmax(120px, 1fr))" }}
        >
          {items.map((p) => (
            <Link key={p.id} to="/person/$id" params={{ id: String(p.id) }} className="outline-none">
              <PersonCard
                person={toPersonCardData(p)}
                tabIndex={-1}
                onAction={(action) => {
                  if (action === "favorite") toggleFavorite(p.id, !p.favorite);
                }}
              />
            </Link>
          ))}
        </div>
      )}
      {q.data && q.data.total > baseItems.length && (
        <p className="text-center text-caption text-tertiary">
          按作品数显示前 {baseItems.length} 位{searching ? "匹配结果" : ""}，可继续输入姓名缩小范围。
        </p>
      )}
    </div>
  );
}
