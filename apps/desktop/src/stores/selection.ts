import { create } from "zustand";

/*
 * 多选状态。Ctrl + 点击加选，Shift + 点击范围选，Ctrl + A 全选，Esc 清除。
 * order 是当前列表的影片顺序，范围选择需要它。
 */
interface SelectionState {
  ids: Set<number>;
  anchor: number | null;
  order: number[];
  setOrder: (order: number[]) => void;
  toggle: (id: number) => void;
  range: (id: number) => void;
  selectAll: () => void;
  clear: () => void;
}

export const useSelection = create<SelectionState>((set, get) => ({
  ids: new Set(),
  anchor: null,
  order: [],
  setOrder: (order) => set({ order }),
  toggle: (id) =>
    set((s) => {
      const ids = new Set(s.ids);
      if (ids.has(id)) ids.delete(id);
      else ids.add(id);
      return { ids, anchor: id };
    }),
  range: (id) => {
    const { anchor, order, ids } = get();
    const a = anchor == null ? -1 : order.indexOf(anchor);
    const b = order.indexOf(id);
    if (a < 0 || b < 0) return get().toggle(id);
    const next = new Set(ids);
    for (const x of order.slice(Math.min(a, b), Math.max(a, b) + 1)) next.add(x);
    set({ ids: next });
  },
  selectAll: () => set((s) => ({ ids: new Set(s.order) })),
  clear: () => set({ ids: new Set(), anchor: null }),
}));
