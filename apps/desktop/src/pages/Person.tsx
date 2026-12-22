import { Button, CardFallback, cn, Segmented, Skeleton, toast } from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import { useParams } from "@tanstack/react-router";
import { Download, Heart, Link2, Pencil, UserRound } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { imageUrl, rpc } from "../api/client";
import { usePersonDetail } from "../api/hooks";
import { EmptyState } from "../components/EmptyState";
import { MovieCardView } from "../components/MovieCard";
import { PersonEditDialog } from "../components/PersonEditDialog";
import { PersonLinkDialog } from "../components/PersonLinkDialog";
import { roleLabel } from "../lib/cards";
import { useDropTarget } from "../stores/drop";

export function Person() {
  const { id } = useParams({ strict: false }) as { id: string };
  const q = usePersonDetail(Number(id));
  const qc = useQueryClient();
  const [role, setRole] = useState("all");
  const [linking, setLinking] = useState(false);
  const [editing, setEditing] = useState(false);
  const [scraping, setScraping] = useState(false);
  const scrapePhoto = async () => {
    setScraping(true);
    try {
      await rpc("people.scrape", { id: Number(id) });
      qc.invalidateQueries();
      toast.success("已刮削演员头像");
    } catch (e) {
      toast.error((e as Error).message);
    } finally {
      setScraping(false);
    }
  };
  // 拖进窗口的图片作为此人的头像
  const name = q.data?.name;
  useEffect(() => {
    if (!name) return;
    useDropTarget.getState().set({ kind: "person", id: Number(id), title: name });
    return () => useDropTarget.getState().set(null);
  }, [id, name]);

  const credits = q.data?.credits ?? [];
  // 同一部影片可能有多个职务（如既导又演），合并为一张卡片
  const grouped = useMemo(() => {
    const map = new Map<
      number,
      { movie: (typeof credits)[number]["movie"]; roles: string[]; characters: string[] }
    >();
    for (const c of credits) {
      const g = map.get(c.movie.id) ?? { movie: c.movie, roles: [], characters: [] };
      g.roles.push(c.role);
      if (c.character) g.characters.push(c.character);
      map.set(c.movie.id, g);
    }
    return [...map.values()];
  }, [credits]);
  const roles = useMemo(() => [...new Set(credits.map((c) => c.role))], [credits]);
  const shown = role === "all" ? grouped : grouped.filter((g) => g.roles.includes(role));

  if (q.isPending)
    return (
      <div className="flex gap-8 px-10 pt-12">
        <Skeleton className="size-44 rounded-full" />
        <div className="flex flex-col justify-center gap-3">
          <Skeleton className="h-10 w-64" />
          <Skeleton className="h-4 w-40" />
        </div>
      </div>
    );
  if (!q.data) return <EmptyState icon={<UserRound />} title="找不到这个人物" />;
  const p = q.data;
  const years = credits.map((c) => c.movie.year).filter((y): y is number => y != null);
  const span = years.length ? `${Math.min(...years)}–${Math.max(...years)}` : undefined;
  const toggleFavorite = () =>
    rpc("people.setFavorite", { id: p.id, favorite: !p.favorite })
      .then(() => qc.invalidateQueries({ queryKey: ["people"] }))
      .catch((e) => toast.error((e as Error).message));

  return (
    <div className="flex flex-col gap-10 pb-20">
      <header className="relative overflow-hidden">
        <div
          aria-hidden
          className="absolute inset-0 opacity-50"
          style={{
            background: `radial-gradient(80% 120% at 15% 0%, color-mix(in srgb, ${p.photo?.color ?? "#3a3f4b"} 80%, transparent), transparent 70%)`,
          }}
        />
        <div className="relative flex items-end gap-8 px-10 pt-14 pb-2">
          <div className="relative size-44 shrink-0 overflow-hidden rounded-full bg-raised shadow-[0_16px_40px_rgb(0_0_0/0.45)] ring-1 ring-white/10">
            {p.photo ? (
              <img src={imageUrl(p.photo.id, 400)} alt={p.name} className="size-full object-cover" />
            ) : (
              <CardFallback title={p.name} variant="initials" />
            )}
          </div>
          <div className="flex min-w-0 flex-1 flex-col gap-2 pb-3">
            <h1 className="selectable text-display tracking-tight">{p.name}</h1>
            {p.originalName && p.originalName !== p.name && (
              <div className="text-title text-secondary">{p.originalName}</div>
            )}
            {p.aliases.length > 0 && (
              <div className="selectable text-caption text-tertiary">又名：{p.aliases.join(" / ")}</div>
            )}
            <div className="tabular flex gap-2 text-body text-secondary">
              <span>{grouped.length} 部作品</span>
              {span && (
                <>
                  <span className="text-tertiary">·</span>
                  <span>{span}</span>
                </>
              )}
              {roles.length > 0 && (
                <>
                  <span className="text-tertiary">·</span>
                  <span>{roles.map((r) => (r === "actor" ? "演员" : (roleLabel[r] ?? r))).join(" / ")}</span>
                </>
              )}
            </div>
          </div>
          <div className="pb-4">
            <div className="flex gap-2">
              <Button
                variant="glass"
                icon={<Heart className={cn(p.favorite && "fill-accent text-accent")} />}
                onClick={toggleFavorite}
              >
                {p.favorite ? "已收藏" : "收藏"}
              </Button>
              <Button variant="glass" icon={<Download />} disabled={scraping} onClick={scrapePhoto}>
                {scraping ? "刮削中…" : "刮削头像"}
              </Button>
              <Button variant="glass" icon={<Pencil />} onClick={() => setEditing(true)}>
                编辑
              </Button>
              <Button variant="glass" icon={<Link2 />} onClick={() => setLinking(true)}>
                别名与关联
              </Button>
            </div>
          </div>
        </div>
        {p.biography && (
          <p className="selectable relative max-w-3xl px-10 pt-4 text-body leading-7 text-secondary">
            {p.biography}
          </p>
        )}
      </header>

      <section className="flex flex-col gap-4 px-10">
        <div className="flex items-center gap-4">
          <h2 className="text-title">作品</h2>
          {roles.length > 1 && (
            <Segmented
              value={role}
              onValueChange={setRole}
              options={[
                { value: "all", label: "全部" },
                ...roles.map((r) => ({ value: r, label: r === "actor" ? "演员" : (roleLabel[r] ?? r) })),
              ]}
            />
          )}
        </div>
        <div
          className="grid gap-x-5 gap-y-7"
          style={{ gridTemplateColumns: "repeat(auto-fill, minmax(160px, 1fr))" }}
        >
          {shown.map((g) => (
            <div key={g.movie.id} className="flex flex-col gap-1">
              <MovieCardView movie={g.movie} width={180} />
              <div
                className={cn(
                  "truncate px-0.5 text-caption text-tertiary",
                  !g.characters.length && !g.roles.some((r) => r !== "actor") && "hidden",
                )}
              >
                {[
                  ...g.roles.filter((r) => r !== "actor").map((r) => roleLabel[r] ?? r),
                  ...g.characters.map((c) => `饰 ${c}`),
                ].join(" · ")}
              </div>
            </div>
          ))}
        </div>
      </section>
      {linking && <PersonLinkDialog person={p} onClose={() => setLinking(false)} />}
      {editing && <PersonEditDialog person={p} onClose={() => setEditing(false)} />}
    </div>
  );
}
