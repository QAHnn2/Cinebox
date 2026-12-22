import { create } from "zustand";

/** 高级搜索弹窗的全局开关（标题栏按钮 / 快捷键打开） */
export const useAdvancedSearch = create<{
  open: boolean;
  show: () => void;
  hide: () => void;
}>((set) => ({
  open: false,
  show: () => set({ open: true }),
  hide: () => set({ open: false }),
}));