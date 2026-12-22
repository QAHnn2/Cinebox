import { create } from "zustand";

/** BitLocker 工具设置弹窗开关，以及巡检收集到的待解锁磁盘 */
export const useBitLocker = create<{
  pending: string[];
  settingsOpen: boolean;
  /** 正在执行解锁（等待 UAC / 系统解锁进程）；期间忽略巡检推送的空列表，避免弹窗中途消失 */
  unlocking: boolean;
  setPending: (pending: string[]) => void;
  setUnlocking: (unlocking: boolean) => void;
  showSettings: () => void;
  hideSettings: () => void;
}>((set) => ({
  pending: [],
  settingsOpen: false,
  unlocking: false,
  setPending: (pending) => set({ pending }),
  setUnlocking: (unlocking) => set({ unlocking }),
  showSettings: () => set({ settingsOpen: true }),
  hideSettings: () => set({ settingsOpen: false }),
}));