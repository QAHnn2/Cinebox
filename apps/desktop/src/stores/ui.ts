import { create } from "zustand";
import { persist } from "zustand/middleware";

export type ThemePref = "system" | "dark" | "light";
export type ViewMode = "grid" | "list" | "banner";

interface UiState {
  theme: ThemePref;
  sidebarCollapsed: boolean;
  /** 海报卡宽度（px），120–280 */
  cardWidth: number;
  /** 影片列表的视图模式 */
  view: ViewMode;
  /** 海报墙使用的卡片模板 id（packages/card-engine） */
  cardTemplate: string;
  /** 影片列表每页数量；0 表示不分页，连续滚动 */
  pageSize: number;
  /** 详情页右侧随机播放一个精彩瞬间（默认开启，可带声音） */
  detailHighlightPreview: boolean;
  setDetailHighlightPreview: (on: boolean) => void;
  setPageSize: (n: number) => void;
  setView: (v: ViewMode) => void;
  setCardTemplate: (id: string) => void;
  setTheme: (t: ThemePref) => void;
  toggleSidebar: () => void;
  setCardWidth: (w: number) => void;
}

/** 界面偏好，持久化到 localStorage；键名与 index.html 中的首帧主题脚本一致 */
export const useUi = create<UiState>()(
  persist(
    (set) => ({
      theme: "system",
      sidebarCollapsed: false,
      cardWidth: 176,
      view: "grid",
      cardTemplate: "builtin.classic",
      pageSize: 0,
      detailHighlightPreview: true,
      setDetailHighlightPreview: (detailHighlightPreview) => set({ detailHighlightPreview }),
      setPageSize: (pageSize) => set({ pageSize }),
      setView: (view) => set({ view }),
      setCardTemplate: (cardTemplate) => set({ cardTemplate }),
      setTheme: (theme) => set({ theme }),
      toggleSidebar: () => set((s) => ({ sidebarCollapsed: !s.sidebarCollapsed })),
      setCardWidth: (cardWidth) => set({ cardWidth: Math.max(120, Math.min(280, cardWidth)) }),
    }),
    { name: "cinebox.ui", version: 1 },
  ),
);

export function resolveTheme(pref: ThemePref): "dark" | "light" {
  if (pref !== "system") return pref;
  return matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}
