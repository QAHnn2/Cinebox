import { create } from "zustand";

/** 当前页面接收拖入图片的对象（影片详情页、人物页注册自己），由 AppShell 读取 */
export interface DropTarget {
  kind: "item" | "person";
  id: number;
  title: string;
}

export const useDropTarget = create<{ target: DropTarget | null; set: (t: DropTarget | null) => void }>(
  (set) => ({
    target: null,
    set: (target) => set({ target }),
  }),
);
