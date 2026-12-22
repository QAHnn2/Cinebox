import { findTemplate, TemplateCard } from "@cinebox/card-engine";
import { BackdropCard, ContextMenu, Skeleton } from "@cinebox/ui";
import { type MouseEvent, memo } from "react";
import { useMovieActions } from "../api/actions";
import { useMovieCard } from "../api/hooks";
import type { MovieCard as Movie } from "../api/types";
import { toMovieCardData } from "../lib/cards";
import { useSelection } from "../stores/selection";
import { useUi } from "../stores/ui";
import { useMovieMenu } from "./useMovieMenu";

interface Props {
  movie: Movie;
  width?: number;
  variant?: "poster" | "backdrop";
  note?: string;
  /** 是否参与多选（海报墙、列表中为 true；首页横排中为 false） */
  selectable?: boolean;
}

/** 应用里的影片卡片：卡片模板 + 动作 + 右键菜单 + 快捷键 + 多选 */
export const MovieCardView = memo(function MovieCardView({
  movie,
  width = 176,
  variant = "poster",
  note,
  selectable = false,
}: Props) {
  const actions = useMovieActions();
  const template = findTemplate(useUi((s) => s.cardTemplate));
  const selected = useSelection((s) => selectable && s.ids.has(movie.id));
  const selecting = useSelection((s) => selectable && s.ids.size > 0);
  const toggle = useSelection((s) => s.toggle);
  const range = useSelection((s) => s.range);
  const menu = useMovieMenu(movie, selectable);
  const data = toMovieCardData(movie, width);

  const onAction = (id: string) => {
    if (id === "play") actions.play(movie);
    else if (id === "favorite") actions.setFavorite([movie], !movie.favorite);
    else if (id === "played") actions.setPlayed([movie], !movie.played);
  };
  // 卡片上的「更多」按钮复用右键菜单：用按钮的点击坐标派发一次 contextmenu 事件，
  // Radix ContextMenu 会就地弹出（CardAction 的 onClick 在冒泡阶段，这里在捕获阶段拦截）
  const openMoreMenu = (e: MouseEvent) => {
    const btn = (e.target as HTMLElement).closest('button[aria-label="更多"]');
    if (!btn) return;
    e.preventDefault();
    e.stopPropagation();
    btn.dispatchEvent(
      new window.MouseEvent("contextmenu", {
        bubbles: true,
        cancelable: true,
        view: window,
        button: 2,
        clientX: e.clientX,
        clientY: e.clientY,
      }),
    );
  };
  const keys = (e: React.KeyboardEvent) => {
    if (e.target !== e.currentTarget) return;
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      actions.play(movie);
    } else if (e.key.toLowerCase() === "w" && !e.ctrlKey) {
      actions.setPlayed([movie], !movie.played);
    } else if (e.key.toLowerCase() === "f" && !e.ctrlKey) {
      actions.setFavorite([movie], !movie.favorite);
    } else if (e.key === " " && selectable) {
      e.preventDefault();
      toggle(movie.id);
    }
  };
  // Ctrl + 点击加选，Shift + 点击范围选；已在多选状态时普通点击也切换选择
  const onClick = (e: MouseEvent) => {
    if (!selectable) return;
    if (e.shiftKey) {
      e.preventDefault();
      range(movie.id);
    } else if (e.ctrlKey || e.metaKey || selecting) {
      e.preventDefault();
      toggle(movie.id);
    }
  };
  const common = {
    onOpen: () => actions.open(movie.id),
    onKeyDown: keys,
    onClick,
    selected,
    selectable: selecting,
    onToggleSelect: () => toggle(movie.id),
    "data-movie-id": movie.id,
  };
  return (
    <>
      <div className="contents" onClickCapture={openMoreMenu}>
        <ContextMenu items={menu.items}>
          {variant === "backdrop" ? (
            <BackdropCard movie={data} note={note} onAction={(id) => onAction(id)} {...common} />
          ) : (
            <TemplateCard
              template={template}
              movie={{ ...data, overview: movie.overview ?? undefined }}
              sizes={`${width}px`}
              onAction={(id) => onAction(id)}
              {...common}
            />
          )}
        </ContextMenu>
      </div>
      {menu.dialogs}
    </>
  );
});

/** 按 ID 懒加载卡片数据的海报卡（海报墙用） */
export const LazyPosterCard = memo(function LazyPosterCard({ id, width }: { id: number; width: number }) {
  const { data } = useMovieCard(id);
  if (!data) return <PosterSkeleton />;
  return <MovieCardView movie={data} width={width} selectable />;
});

export function PosterSkeleton() {
  return (
    <div className="flex flex-col gap-2.5">
      <Skeleton className="aspect-[2/3] w-full" />
      <Skeleton className="h-4 w-3/4" />
      <Skeleton className="h-3 w-1/2" />
    </div>
  );
}
