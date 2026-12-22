import { Button, blurhashToDataUrl, Chip, formatRuntime, Skeleton } from "@cinebox/ui";
import { Link } from "@tanstack/react-router";
import { Info, Play, Star } from "lucide-react";
import { useMovieActions } from "../api/actions";
import { imageUrl } from "../api/client";
import { useHome, useLibraries } from "../api/hooks";
import type { MovieCard } from "../api/types";
import { MovieCardView } from "../components/MovieCard";
import { Shelf, ShelfItem } from "../components/Shelf";
import { Welcome } from "./Welcome";

export function Home() {
  const libs = useLibraries();
  const home = useHome();
  if (libs.isPending) return null;
  if (!libs.data?.length) return <Welcome />;
  if (home.isPending) return <HomeSkeleton />;
  const sections = home.data?.sections ?? [];
  return (
    <div className="flex flex-col gap-10 pb-16">
      {home.data?.spotlight ? <Spotlight movie={home.data.spotlight} /> : <div className="h-6" />}
      {sections.map((s) => (
        <Shelf
          key={s.id}
          title={s.title}
          itemWidth={s.id === "continue" ? 320 : 160}
          action={
            s.id === "recent" ? (
              <Link to="/movies" className="text-caption text-secondary hover:text-accent">
                全部 →
              </Link>
            ) : undefined
          }
        >
          {s.items.map((m) => (
            <ShelfItem key={m.id} width={s.id === "continue" ? 320 : 160}>
              <MovieCardView
                movie={m}
                width={s.id === "continue" ? 320 : 160}
                variant={s.id === "continue" ? "backdrop" : "poster"}
              />
            </ShelfItem>
          ))}
        </Shelf>
      ))}
      {sections.length === 0 && (
        <p className="px-8 text-body text-tertiary">正在扫描媒体库，影片会陆续出现在这里。</p>
      )}
    </div>
  );
}

/** 首页顶部大图：背景图 + 标题 + 简介 + 播放 */
function Spotlight({ movie: m }: { movie: MovieCard }) {
  const a = useMovieActions();
  const bd = m.backdrop;
  return (
    <section className="relative h-[440px] overflow-hidden">
      {bd && (
        <img
          src={imageUrl(bd.id, 1920)}
          alt=""
          className="absolute inset-0 size-full object-cover animate-[cbx-fade-in_var(--motion-slow)]"
          style={{
            backgroundImage: bd.blurhash ? `url(${blurhashToDataUrl(bd.blurhash)})` : undefined,
            backgroundSize: "cover",
          }}
        />
      )}
      <div className="absolute inset-0 bg-[linear-gradient(90deg,var(--bg-base)_0%,color-mix(in_srgb,var(--bg-base)_75%,transparent)_40%,transparent_75%)]" />
      <div className="absolute inset-x-0 bottom-0 h-2/3 bg-[linear-gradient(0deg,var(--bg-base),transparent)]" />
      <div className="relative flex h-full max-w-xl flex-col justify-end gap-4 px-10 pb-10">
        <div className="text-caption font-semibold tracking-[0.2em] text-accent uppercase">今日推荐</div>
        {m.logo ? (
          <img
            src={imageUrl(m.logo.id, 800)}
            alt={m.title}
            className="max-h-24 max-w-[420px] object-contain object-left"
          />
        ) : (
          <h1 className="text-display tracking-tight text-balance">{m.title}</h1>
        )}
        <div className="tabular flex flex-wrap items-center gap-2 text-body text-secondary">
          {m.rating != null && (
            <span className="flex items-center gap-1 font-semibold text-primary">
              <Star className="size-4 fill-rating text-rating" />
              {m.rating.toFixed(1)}
            </span>
          )}
          {m.year && <span>{m.year}</span>}
          {m.runtimeMin && <span>· {formatRuntime(m.runtimeMin)}</span>}
          {m.genres.slice(0, 3).map((g) => (
            <Chip key={g} tone="outline" className="h-6 border-white/15 bg-white/5 text-primary">
              {g}
            </Chip>
          ))}
        </div>
        <div className="mt-1 flex gap-2">
          <Button
            variant="primary"
            size="lg"
            icon={<Play className="fill-current" />}
            disabled={m.offline}
            onClick={() => a.play(m)}
          >
            播放
          </Button>
          <Button variant="glass" size="lg" icon={<Info />} onClick={() => a.open(m.id)}>
            详情
          </Button>
        </div>
      </div>
    </section>
  );
}

function HomeSkeleton() {
  return (
    <div className="flex flex-col gap-8 p-8">
      <Skeleton className="h-80 w-full rounded-lg" />
      <div className="flex gap-5">
        {Array.from({ length: 6 }, (_, i) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: 骨架
          <Skeleton key={i} className="aspect-[2/3] w-40" />
        ))}
      </div>
    </div>
  );
}
