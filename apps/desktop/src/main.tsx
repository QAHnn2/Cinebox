import { Toaster, TooltipProvider } from "@cinebox/ui";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { appWindow } from "./lib/platform";
import { router } from "./router";
import { resolveTheme, useUi } from "./stores/ui";
import "./app.css";

const queryClient = new QueryClient({
  defaultOptions: { queries: { staleTime: 60_000, refetchOnWindowFocus: false } },
});

function useThemeSync() {
  const pref = useUi((s) => s.theme);
  const [theme, setTheme] = useState(() => resolveTheme(pref));
  useEffect(() => {
    const apply = () => {
      const t = resolveTheme(pref);
      document.documentElement.dataset.theme = t;
      setTheme(t);
    };
    apply();
    const mq = matchMedia("(prefers-color-scheme: dark)");
    mq.addEventListener("change", apply);
    return () => mq.removeEventListener("change", apply);
  }, [pref]);
  return theme;
}

function App() {
  const theme = useThemeSync();
  // 首帧渲染后再显示窗口
  useEffect(() => {
    requestAnimationFrame(() => appWindow.show());
  }, []);
  return (
    <QueryClientProvider client={queryClient}>
      <TooltipProvider delayDuration={500} skipDelayDuration={200}>
        <RouterProvider router={router} />
        <Toaster theme={theme} />
      </TooltipProvider>
    </QueryClientProvider>
  );
}

// 屏蔽浏览器默认右键菜单（输入框除外），由应用自己的右键菜单接管
window.addEventListener("contextmenu", (e) => {
  const t = e.target as HTMLElement;
  if (!t.closest("input, textarea, .selectable")) e.preventDefault();
});

const rootEl = document.getElementById("root");
if (!rootEl) throw new Error("index.html 缺少 #root");

createRoot(rootEl).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
