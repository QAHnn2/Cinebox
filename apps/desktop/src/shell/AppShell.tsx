import { toast } from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import { Outlet } from "@tanstack/react-router";
import { useCallback, useEffect, useRef, useState } from "react";
import { rpc } from "../api/client";
import { useBackendSync } from "../api/hooks";
import { undoLast, withUndo } from "../api/undo";
import { AddLibraryDialog, useAddLibrary } from "../components/AddLibrary";
import { BitLockerDialog } from "../components/BitLockerDialog";
import { BitLockerUnlockPrompt } from "../components/BitLockerUnlockPrompt";
import { EmbeddedPlayer } from "../components/EmbeddedPlayer";
import { PlayChooserDialog } from "../components/PlayChooserDialog";
import { isTauri } from "../lib/platform";
import { useBitLocker } from "../stores/bitlocker";
import { useDropTarget } from "../stores/drop";
import { CommandPalette, usePalette } from "./CommandPalette";
import { Sidebar } from "./Sidebar";
import { ScrollContext } from "./scroll";
import { TitleBar } from "./TitleBar";
import { useGlobalShortcuts } from "./useShortcuts";

const IMAGE_RE = /\.(jpe?g|png|webp|gif|bmp)$/i;

export function AppShell() {
  const scrollRef = useRef<HTMLElement>(null);
  const showPalette = usePalette((s) => s.show);
  const focusSearch = useCallback(() => showPalette(), [showPalette]);
  useGlobalShortcuts(focusSearch);
  const jobs = useBackendSync();
  const showAdd = useAddLibrary((s) => s.show);
  const bitlockerSettingsOpen = useBitLocker((s) => s.settingsOpen);
  const target = useDropTarget((s) => s.target);
  const [dragging, setDragging] = useState<null | "images" | "folders">(null);
  const qc = useQueryClient();

  // Ctrl+Z 撤销最近一次编辑（输入框内保留系统的撤销）
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement;
      if (
        (e.ctrlKey || e.metaKey) &&
        !e.shiftKey &&
        e.key.toLowerCase() === "z" &&
        !t.closest?.("input, textarea, [contenteditable]")
      ) {
        e.preventDefault();
        undoLast(qc);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [qc]);

  /*
   * 拖放：桌面应用使用系统的拖放事件，能拿到文件的完整路径。
   * - 图片文件 + 当前在影片详情 / 人物页 → 添加为图片（竖图海报、横图背景；人物为头像）
   * - 文件夹 → 添加为媒体库
   */
  useEffect(() => {
    if (!isTauri) return;
    let un: (() => void) | undefined;
    let cancelled = false;
    import("@tauri-apps/api/webview").then(({ getCurrentWebview }) =>
      getCurrentWebview()
        .onDragDropEvent((ev) => {
          const p = ev.payload;
          if (p.type === "enter") {
            const t = useDropTarget.getState().target;
            setDragging(t && p.paths.every((x) => IMAGE_RE.test(x)) ? "images" : "folders");
          } else if (p.type === "leave") {
            setDragging(null);
          } else if (p.type === "drop") {
            setDragging(null);
            const t = useDropTarget.getState().target;
            const images = p.paths.filter((x) => IMAGE_RE.test(x));
            if (t && images.length) {
              withUndo(qc, `已为“${t.title}”添加 ${images.length} 张图片`, async () => {
                for (const path of images) {
                  await rpc("artworks.add", {
                    owner: { kind: t.kind, id: t.id },
                    type: "auto",
                    path,
                    primary: t.kind === "person",
                  });
                }
              });
            } else if (images.length && !t) {
              toast("打开一部影片或一位人物后，再把图片拖进来");
            } else {
              showAdd(p.paths.filter((x) => !IMAGE_RE.test(x)));
            }
          }
        })
        .then((f) => {
          if (cancelled) f();
          else un = f;
        }),
    );
    return () => {
      cancelled = true;
      un?.();
    };
  }, [qc, showAdd]);

  return (
    <ScrollContext.Provider value={scrollRef}>
      <div className="flex h-full flex-col">
        <TitleBar jobs={jobs} />
        <div className="flex min-h-0 flex-1">
          <Sidebar jobs={jobs} />
          <main ref={scrollRef} className="relative min-w-0 flex-1 overflow-y-auto [scrollbar-gutter:stable]">
            <Outlet />
          </main>
        </div>
        {dragging && (
          <div className="pointer-events-none fixed inset-3 z-50 flex items-center justify-center rounded-xl border-2 border-dashed border-accent bg-accent-soft text-title text-accent backdrop-blur-sm">
            {dragging === "images" && target ? `松开以添加到“${target.title}”` : "松开以添加为媒体库"}
          </div>
        )}
      </div>
      <CommandPalette />
      <AddLibraryDialog />
      <PlayChooserDialog />
      <EmbeddedPlayer />
      {bitlockerSettingsOpen && <BitLockerDialog />}
      <BitLockerUnlockPrompt />
    </ScrollContext.Provider>
  );
}
