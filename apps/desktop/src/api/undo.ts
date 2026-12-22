import { toast } from "@cinebox/ui";
import type { QueryClient } from "@tanstack/react-query";
import { rpc } from "./client";

/** 撤销最近一次编辑（Ctrl+Z 或 Toast 上的"撤销"按钮） */
export async function undoLast(qc: QueryClient) {
  try {
    const r = await rpc<{ label: string } | null>("undo.last");
    if (!r) {
      toast("没有可以撤销的操作");
      return;
    }
    qc.invalidateQueries();
    toast(`已撤销：${r.label}`);
  } catch (e) {
    toast.error(`撤销失败：${(e as Error).message}`);
  }
}

/** 执行一个可撤销的操作，成功后弹出带"撤销"按钮的提示 */
export async function withUndo(qc: QueryClient, message: string, run: () => Promise<unknown>) {
  try {
    await run();
    qc.invalidateQueries();
    toast(message, { action: { label: "撤销", onClick: () => undoLast(qc) } });
  } catch (e) {
    toast.error((e as Error).message);
  }
}
