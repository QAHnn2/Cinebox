import { toast } from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import { useRouter } from "@tanstack/react-router";
import { useCallback } from "react";
import { rpc } from "./client";
import { qk } from "./hooks";
import type { MovieCard, PlayResult } from "./types";
import { isTauri } from "../lib/platform";
import { usePlayer } from "../stores/player";

/** 卡片与详情页共用的动作：播放、看过、收藏、打开文件夹。带乐观更新与撤销。 */
export function useMovieActions() {
  const qc = useQueryClient();
  const router = useRouter();

  const patchCards = useCallback(
    (ids: number[], patch: Partial<MovieCard>) => {
      for (const id of ids) {
        qc.setQueryData<MovieCard>(qk.movieCard(id), (c) => (c ? { ...c, ...patch } : c));
      }
    },
    [qc],
  );

  const refresh = useCallback(
    (ids: number[]) => {
      for (const id of ids) qc.invalidateQueries({ queryKey: qk.detail(id) });
      qc.invalidateQueries({ queryKey: qk.home });
      qc.invalidateQueries({ queryKey: qk.plaza });
      qc.invalidateQueries({ queryKey: ["highlights"] });
      qc.invalidateQueries({ queryKey: ["movies", "ids"] });
      qc.invalidateQueries({ queryKey: ["collections"] });
    },
    [qc],
  );

  /** 播放只会改变「看过/最近播放」，不应让正在浏览的列表、首页栏目立刻重排或把影片抽走；
   *  只把这些缓存标为过期，等用户手动刷新、重新进入页面时再更新。 */
  const refreshAfterPlay = useCallback(
    (id: number) => {
      qc.invalidateQueries({ queryKey: qk.detail(id) });
      for (const key of [qk.home, qk.plaza, ["movies", "ids"], ["collections"], ["highlights"]]) {
        qc.invalidateQueries({ queryKey: key, refetchType: "none" });
      }
    },
    [qc],
  );

  const applyPlayResult = useCallback(
    async (
      res: Exclude<PlayResult, { mode: "choose" }>,
      movie: Pick<MovieCard, "id" | "title">,
      startMs?: number,
    ) => {
      if (res.mode === "builtin") {
        if (!isTauri) {
          toast.error("内置播放器仅支持桌面应用");
          return;
        }
        usePlayer.getState().open({
          id: res.id,
          title: res.title || movie.title,
          path: res.path,
          startMs: res.startMs ?? startMs ?? 0,
          vlcPath: res.vlcPath || null,
          width: res.width ?? null,
          height: res.height ?? null,
        });
      } else {
        toast(`正在播放《${movie.title}》`);
      }
      patchCards([movie.id], { played: true });
      refreshAfterPlay(movie.id);
    },
    [patchCards, refreshAfterPlay],
  );

  const play = useCallback(
    async (
      movie: Pick<MovieCard, "id" | "title">,
      fileId?: number,
      startMs?: number,
      playerKind?: "builtin" | "system" | "custom",
    ) => {
      try {
        const res = await rpc<PlayResult>("movies.play", {
          id: movie.id,
          fileId: fileId ?? null,
          startMs: startMs ?? null,
          ...(playerKind ? { player: playerKind } : {}),
        });
        if (res.mode === "choose") {
          usePlayer.getState().askChoose({
            id: movie.id,
            title: movie.title,
            options: res.options,
            onPick: async (kind) => {
              try {
                const r = await rpc<PlayResult>("movies.play", {
                  id: movie.id,
                  fileId: fileId ?? null,
                  startMs: startMs ?? null,
                  player: kind,
                });
                if (r.mode !== "choose") await applyPlayResult(r, movie, startMs);
              } catch (e) {
                toast.error((e as Error).message);
              }
            },
          });
          return;
        }
        await applyPlayResult(res, movie, startMs);
      } catch (e) {
        toast.error((e as Error).message);
      }
    },
    [applyPlayResult],
  );

  const setPlayed = useCallback(
    async (movies: Pick<MovieCard, "id" | "played" | "title">[], played: boolean, silent = false) => {
      const ids = movies.map((m) => m.id);
      patchCards(ids, { played });
      try {
        await rpc("movies.setPlayed", { ids, played });
        refresh(ids);
        if (!silent) {
          const label = movies.length === 1 ? `《${movies[0]?.title}》` : `${movies.length} 部影片`;
          toast(played ? `已将${label}标记为看过` : `已将${label}标记为未看`, {
            action: { label: "撤销", onClick: () => setPlayed(movies, !played, true) },
          });
        }
      } catch (e) {
        patchCards(ids, { played: !played });
        toast.error((e as Error).message);
      }
    },
    [patchCards, refresh],
  );

  const setFavorite = useCallback(
    async (movies: Pick<MovieCard, "id" | "title">[], favorite: boolean) => {
      const ids = movies.map((m) => m.id);
      patchCards(ids, { favorite });
      try {
        await rpc("movies.setFavorite", { ids, favorite });
        refresh(ids);
      } catch (e) {
        patchCards(ids, { favorite: !favorite });
        toast.error((e as Error).message);
      }
    },
    [patchCards, refresh],
  );

  const setRating = useCallback(
    async (id: number, rating: number | null) => {
      patchCards([id], { userRating: rating });
      await rpc("movies.setRating", { id, rating }).catch((e) => toast.error((e as Error).message));
      refresh([id]);
    },
    [patchCards, refresh],
  );

  const revealFolder = useCallback(async (id: number) => {
    await rpc("movies.revealFolder", { id }).catch((e) => toast.error((e as Error).message));
  }, []);

  const revealFile = useCallback(async (path: string) => {
    await rpc("files.reveal", { path }).catch((e) => toast.error((e as Error).message));
  }, []);

  const open = useCallback(
    (id: number) => router.navigate({ to: "/movie/$id", params: { id: String(id) } }),
    [router],
  );

  return { play, setPlayed, setFavorite, setRating, revealFolder, revealFile, open };
}
