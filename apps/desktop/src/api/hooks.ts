import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { onBackendEvent, rpc } from "./client";
import { useBitLocker } from "../stores/bitlocker";
import type {
  CollectionCard,
  CollectionDetail,
  Facets,
  GenreCatalog,
  Filter,
  JobStatus,
  Library,
  MovieCard,
  MovieDetail,
  PersonCard,
  PersonDetail,
  PlayerSettings,
  PlazaData,
  RemoteShare,
  SearchHit,
  Sort,
  TaskRecord,
} from "./types";

/*
 * 数据层：TanStack Query 缓存后端查询。
 * 后端的 library:changed 事件到达时让相关查询失效，界面在扫描过程中实时更新。
 */

export const qk = {
  libraries: ["libraries"] as const,
  remotes: ["remotes"] as const,
  movieIds: (f: Filter, s: Sort) => ["movies", "ids", f, s] as const,
  movieCard: (id: number) => ["movies", "card", id] as const,
  facets: (lib?: number | null) => ["movies", "facets", lib ?? null] as const,
  genres: ["genres"] as const,
  detail: (id: number) => ["movies", "detail", id] as const,
  person: (id: number) => ["people", id] as const,
  people: ["people", "list"] as const,
  collections: ["collections"] as const,
  collection: (id: number) => ["collections", id] as const,
  home: ["home"] as const,
  plaza: ["plaza"] as const,
  search: (q: string) => ["search", q] as const,
  player: ["settings", "player"] as const,
  nsfw: ["settings", "nsfw"] as const,
  tasks: ["tasks"] as const,
};

/** 订阅后端事件，在应用根部调用一次 */
export function useBackendSync() {
  const qc = useQueryClient();
  const [jobs, setJobs] = useState<JobStatus[]>([]);
  useEffect(() => {
    rpc<JobStatus[]>("jobs.status").then(setJobs, () => {});
    rpc<{ drives: string[] }>("bitlocker.pending").then(
      (r) => useBitLocker.getState().setPending(r.drives ?? []),
      () => {},
    );
    let pending: ReturnType<typeof setTimeout> | null = null;
    let pendingTasks: ReturnType<typeof setTimeout> | null = null;
    const un = onBackendEvent((e) => {
      if (e.event === "jobs") setJobs(e.payload as JobStatus[]);
      if (e.event === "tasks") {
        if (pendingTasks) return;
        pendingTasks = setTimeout(() => {
          pendingTasks = null;
          qc.invalidateQueries({ queryKey: qk.tasks });
        }, 300);
      }
      if (e.event === "library:changed") {
        // 合并 300ms 内的多次变化，避免扫描时频繁刷新
        if (pending) return;
        pending = setTimeout(() => {
          pending = null;
          qc.invalidateQueries({ predicate: (q) => q.queryKey[0] !== "settings" });
        }, 300);
      }
      if (e.event === "genres") {
        qc.invalidateQueries({ queryKey: qk.genres });
      }
      if (e.event === "bitlocker:unlock-required") {
        // 解锁请求进行中时不要用巡检快照清空待解锁列表，否则确认弹窗会在操作中途一闪而过
        if (useBitLocker.getState().unlocking) return;
        const drives = (e.payload as { drives?: string[] } | null)?.drives ?? [];
        useBitLocker.getState().setPending(drives);
      }
    });
    return () => {
      un();
      if (pending) clearTimeout(pending);
      if (pendingTasks) clearTimeout(pendingTasks);
    };
  }, [qc]);
  return jobs;
}

export const useTasks = (enabled = true) =>
  useQuery({
    queryKey: qk.tasks,
    queryFn: () => rpc<TaskRecord[]>("tasks.list", { limit: 200 }),
    enabled,
    refetchInterval: enabled ? 2000 : false,
  });

export const useLibraries = () =>
  useQuery({ queryKey: qk.libraries, queryFn: () => rpc<Library[]>("libraries.list") });

/** 已配置的 SMB / WebDAV 网络共享及其挂载状态 */
export const useRemoteShares = () =>
  useQuery({
    queryKey: qk.remotes,
    queryFn: () => rpc<RemoteShare[]>("remote.list"),
    refetchOnWindowFocus: false,
  });

export const useMovieIds = (filter: Filter, sort: Sort) =>
  useQuery({
    queryKey: qk.movieIds(filter, sort),
    queryFn: () => rpc<number[]>("movies.ids", { filter, sort }),
    placeholderData: keepPreviousData,
  });

export const useFacets = (libraryId?: number | null) =>
  useQuery({
    queryKey: qk.facets(libraryId),
    queryFn: () => rpc<Facets>("movies.facets", { libraryId: libraryId ?? null }),
  });

/** 启用媒体库中所有电影类型（后端文件缓存 + 定时刷新） */
export const useGenres = () =>
  useQuery({
    queryKey: qk.genres,
    queryFn: () => rpc<GenreCatalog>("genres.list"),
    staleTime: 5 * 60_000,
  });

export const useMovieDetail = (id: number) =>
  useQuery({
    queryKey: qk.detail(id),
    queryFn: () => rpc<{ detail: MovieDetail; sameDirector: MovieCard[] }>("movies.detail", { id }),
    enabled: id > 0,
  });

export const useHighlights = (id: number) =>
  useQuery({
    queryKey: ["highlights", id],
    queryFn: () => rpc<number[]>("highlights.list", { id }),
    enabled: id > 0,
  });

/** 高光时刻对应的视频截图（data URL），按时刻列表缓存 */
export const useHighlightFrames = (id: number, times: number[]) =>
  useQuery({
    queryKey: ["highlightFrames", id, times.join(",")],
    queryFn: () =>
      rpc<{ frames: { timeMs: number; dataUrl: string }[] }>("highlights.frames", {
        id,
        timesMs: times,
      }),
    enabled: id > 0 && times.length > 0,
    staleTime: 10 * 60_000,
  });

export const usePersonDetail = (id: number) =>
  useQuery({ queryKey: qk.person(id), queryFn: () => rpc<PersonDetail>("people.detail", { id }) });

export const usePeople = (q = "", favoriteOnly = false) =>
  useQuery({
    queryKey: [...qk.people, q.trim(), favoriteOnly] as const,
    queryFn: () =>
      rpc<{ items: PersonCard[]; total: number }>("people.list", {
        q: q.trim() || undefined,
        favorite: favoriteOnly || undefined,
        limit: 600,
      }),
    placeholderData: keepPreviousData,
  });

export const useCollections = (q = "", favoriteOnly = false) =>
  useQuery({
    queryKey: [...qk.collections, q.trim(), favoriteOnly] as const,
    queryFn: () =>
      rpc<CollectionCard[]>("collections.list", {
        q: q.trim() || undefined,
        favorite: favoriteOnly || undefined,
      }),
    placeholderData: keepPreviousData,
  });

export const useCollection = (id: number) =>
  useQuery({
    queryKey: qk.collection(id),
    queryFn: () => rpc<CollectionDetail>("collections.detail", { id }),
  });

export const useHome = () =>
  useQuery({
    queryKey: qk.home,
    queryFn: () =>
      rpc<{ spotlight: MovieCard | null; sections: { id: string; title: string; items: MovieCard[] }[] }>(
        "home.sections",
      ),
    staleTime: 5 * 60_000,
  });

export const usePlaza = () =>
  useQuery({
    queryKey: qk.plaza,
    queryFn: () => rpc<PlazaData>("plaza.get"),
    staleTime: 15_000,
    refetchOnMount: "always",
  });

export const useSearch = (q: string) =>
  useQuery({
    queryKey: qk.search(q),
    queryFn: () => rpc<SearchHit[]>("search", { q }),
    enabled: q.trim().length > 0,
    placeholderData: keepPreviousData,
    staleTime: 30_000,
  });

export const usePlayerSettings = () =>
  useQuery({ queryKey: qk.player, queryFn: () => rpc<PlayerSettings>("settings.player.get") });

export const useNsfw = () =>
  useQuery({ queryKey: qk.nsfw, queryFn: () => rpc<boolean>("settings.nsfw.get") });

/*
 * 卡片批量加载器：同一帧内所有卡片的请求合并成一次 movies.cards 调用。
 * 海报墙滚动时每张卡片各自 useQuery(qk.movieCard(id))，由这里统一批量取数，
 * 既能按卡片粒度缓存与失效，又不会产生逐条 IPC。
 */
let batch: { ids: Set<number>; waiters: Map<number, ((c: MovieCard | undefined) => void)[]> } | null = null;

function loadCard(id: number): Promise<MovieCard | undefined> {
  return new Promise((resolve) => {
    if (!batch) {
      const b = {
        ids: new Set<number>(),
        waiters: new Map<number, ((c: MovieCard | undefined) => void)[]>(),
      };
      batch = b;
      queueMicrotask(async () => {
        batch = null;
        const ids = [...b.ids];
        let cards: MovieCard[] = [];
        try {
          cards = await rpc<MovieCard[]>("movies.cards", { ids });
        } catch {
          /* 失败时各卡片保持加载态，下次失效时重试 */
        }
        const byId = new Map(cards.map((c) => [c.id, c]));
        for (const [cid, ws] of b.waiters) for (const w of ws) w(byId.get(cid));
      });
    }
    batch.ids.add(id);
    const list = batch.waiters.get(id) ?? [];
    list.push(resolve);
    batch.waiters.set(id, list);
  });
}

export const useMovieCard = (id: number) =>
  useQuery({
    queryKey: qk.movieCard(id),
    queryFn: async () => (await loadCard(id)) ?? null,
    staleTime: 60_000,
    gcTime: 5 * 60_000,
  });

/** 预取一批卡片（虚拟列表把可见区上下的卡片提前装进缓存） */
export function usePrefetchCards(ids: number[]) {
  const qc = useQueryClient();
  const key = ids.join(",");
  useEffect(() => {
    for (const id of key ? key.split(",").map(Number) : []) {
      qc.prefetchQuery({
        queryKey: qk.movieCard(id),
        queryFn: async () => (await loadCard(id)) ?? null,
        staleTime: 60_000,
      });
    }
  }, [key, qc]);
}

export const useSmartLists = () =>
  useQuery({
    queryKey: ["smartLists"],
    queryFn: () => rpc<import("./types").SmartList[]>("smartLists.list"),
  });

export const useManualCollections = () =>
  useQuery({
    queryKey: ["collections", "manual"],
    queryFn: () => rpc<import("./types").CollectionRow[]>("collections.manual"),
  });

export const useTags = () =>
  useQuery({ queryKey: ["tags"], queryFn: () => rpc<import("./types").TagInfo[]>("tags.list") });

export const useScrapers = () =>
  useQuery({ queryKey: ["scrapers"], queryFn: () => rpc<import("./types").ScraperRow[]>("scrapers.list") });

export const useScraperKinds = () =>
  useQuery({
    queryKey: ["scrapers", "kinds"],
    queryFn: () => rpc<import("./types").ScraperKind[]>("scrapers.kinds"),
    staleTime: Number.POSITIVE_INFINITY,
  });
