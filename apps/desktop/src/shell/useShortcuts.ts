import { useRouter } from "@tanstack/react-router";
import { useEffect } from "react";
import { useUi } from "../stores/ui";

/** 全局快捷键与鼠标侧键。规范见 docs/02-交互与视觉设计.md §5.1 */
export function useGlobalShortcuts(focusSearch: () => void) {
  const router = useRouter();
  const toggleSidebar = useUi((s) => s.toggleSidebar);
  const setCardWidth = useUi((s) => s.setCardWidth);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      if (mod && e.key.toLowerCase() === "k") {
        e.preventDefault();
        focusSearch();
      } else if (mod && e.key.toLowerCase() === "b") {
        e.preventDefault();
        toggleSidebar();
      } else if (mod && (e.key === "=" || e.key === "+")) {
        e.preventDefault();
        setCardWidth(useUi.getState().cardWidth + 16);
      } else if (mod && e.key === "-") {
        e.preventDefault();
        setCardWidth(useUi.getState().cardWidth - 16);
      } else if (e.altKey && e.key === "ArrowLeft") {
        e.preventDefault();
        router.history.back();
      } else if (e.altKey && e.key === "ArrowRight") {
        e.preventDefault();
        router.history.forward();
      }
    };
    // 鼠标侧键：3 = 后退，4 = 前进
    const onMouse = (e: MouseEvent) => {
      if (e.button === 3) {
        e.preventDefault();
        router.history.back();
      } else if (e.button === 4) {
        e.preventDefault();
        router.history.forward();
      }
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("mouseup", onMouse);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("mouseup", onMouse);
    };
  }, [router, toggleSidebar, setCardWidth, focusSearch]);
}
