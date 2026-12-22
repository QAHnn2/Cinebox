import { create } from "zustand";

/** 任务中心弹窗开关 */
export const useTaskCenter = create<{
  open: boolean;
  show: () => void;
  hide: () => void;
}>((set) => ({
  open: false,
  show: () => set({ open: true }),
  hide: () => set({ open: false }),
}));