import { CardFallback, Kbd } from "@cinebox/ui";
import * as D from "@radix-ui/react-dialog";
import { useRouter } from "@tanstack/react-router";
import { Command } from "cmdk";
import { Film, FolderPlus, Home, Layers, Moon, RefreshCw, Search, Settings, Sun, Users, Wrench } from "lucide-react";
import { type ReactNode, useDeferredValue, useState } from "react";
import { create } from "zustand";
import { useMovieActions } from "../api/actions";
import { imageUrl, rpc } from "../api/client";
import { useSearch } from "../api/hooks";
import type { SearchHit } from "../api/types";
import { useAddLibrary } from "../components/AddLibrary";
import { useUi } from "../stores/ui";

/*
 * 命令面板（Ctrl+K）：同时搜索影片、人物、系列；以 > 开头切换为命令。
 * 规范见 docs/02-交互与视觉设计.md §4.5。插件注册的命令将来也出现在这里。
 */

export const usePalette = create<{
  open: boolean;
  query: string;
  show: (q?: string) => void;
  hide: () => void;
}>((set) => ({
  open: false,
  query: "",
  show: (query = "") => set({ open: true, query }),
  hide: () => set({ open: false }),
}));

const groupLabel: Record<string, string> = { movie: "影片", person: "人物", collection: "系列" };

export function CommandPalette() {
  const { open, query: initial, hide } = usePalette();
  return open ? <Palette initial={initial} onClose={hide} /> : null;
}

function Palette({ initial, onClose }: { initial: string; onClose: () => void }) {
  const [q, setQ] = useState(initial);
  const deferred = useDeferredValue(q);
  const isCommand = q.startsWith(">");
  const search = useSearch(isCommand ? "" : deferred);
  const router = useRouter();
  const actions = useMovieActions();
  const showAdd = useAddLibrary((s) => s.show);
  const setTheme = useUi((s) => s.setTheme);
  const hits = search.data ?? [];

  const go = (h: SearchHit, play = false) => {
    onClose();
    if (h.entity === "movie") {
      if (play) actions.play({ id: h.id, title: h.title });
      else router.navigate({ to: "/movie/$id", params: { id: String(h.id) } });
    } else if (h.entity === "person") router.navigate({ to: "/person/$id", params: { id: String(h.id) } });
    else router.navigate({ to: "/collection/$id", params: { id: String(h.id) } });
  };

  const commands: { id: string; label: string; icon: ReactNode; run: () => void; keywords?: string }[] = [
    { id: "home", label: "前往首页", icon: <Home />, run: () => router.navigate({ to: "/" }) },
    { id: "movies", label: "前往电影", icon: <Film />, run: () => router.navigate({ to: "/movies" }) },
    {
      id: "collections",
      label: "前往系列",
      icon: <Layers />,
      run: () => router.navigate({ to: "/collections" }),
    },
    { id: "people", label: "前往人物", icon: <Users />, run: () => router.navigate({ to: "/people" }) },
    { id: "add", label: "添加媒体库", icon: <FolderPlus />, run: () => showAdd(), keywords: "文件夹 folder" },
    {
      id: "scan",
      label: "扫描所有媒体库",
      icon: <RefreshCw />,
      run: () => rpc("libraries.scan", {}),
      keywords: "刷新 rescan",
    },
    { id: "dark", label: "切换到深色主题", icon: <Moon />, run: () => setTheme("dark"), keywords: "theme" },
    { id: "light", label: "切换到浅色主题", icon: <Sun />, run: () => setTheme("light"), keywords: "theme" },
    {
      id: "tools",
      label: "打开工具",
      icon: <Wrench />,
      run: () => router.navigate({ to: "/tools" }),
      keywords: "toolbox 去重 清理",
    },
    {
      id: "settings",
      label: "打开设置",
      icon: <Settings />,
      run: () => router.navigate({ to: "/settings" }),
    },
  ];

  const groups = ["movie", "person", "collection"]
    .map((e) => ({ entity: e, items: hits.filter((h) => h.entity === e) }))
    .filter((g) => g.items.length);

  return (
    <D.Root open onOpenChange={(o) => !o && onClose()}>
      <D.Portal>
        <D.Overlay className="fixed inset-0 z-50 bg-scrim backdrop-blur-[2px] animate-[cbx-fade-in_var(--motion-fast)]" />
        <D.Content
          aria-describedby={undefined}
          className="fixed top-[12vh] left-1/2 z-50 w-[min(640px,calc(100vw-48px))] -translate-x-1/2 overflow-hidden rounded-xl border border-border-subtle bg-overlay shadow-overlay outline-none animate-[cbx-pop-in_var(--motion-base)_var(--ease-standard)]"
        >
          <D.Title className="sr-only">搜索与命令</D.Title>
          <Command shouldFilter={isCommand} loop className="flex flex-col">
            <div className="flex items-center gap-3 border-b border-border-subtle px-4">
              <Search className="size-4 shrink-0 text-tertiary" />
              <Command.Input
                value={q}
                onValueChange={setQ}
                placeholder="搜索影片、人物、系列… 支持模糊匹配与拼音首字母；输入 > 执行命令"
                className="h-13 flex-1 bg-transparent text-title font-normal outline-none placeholder:text-body placeholder:text-tertiary"
              />
              <Kbd>Esc</Kbd>
            </div>
            <Command.List className="max-h-[min(60vh,480px)] overflow-y-auto p-2 [&_[cmdk-group-heading]]:px-2 [&_[cmdk-group-heading]]:pt-2 [&_[cmdk-group-heading]]:pb-1.5 [&_[cmdk-group-heading]]:text-caption [&_[cmdk-group-heading]]:text-tertiary">
              {isCommand ? (
                <Command.Group heading="命令">
                  {commands.map((c) => (
                    <Item
                      key={c.id}
                      value={`${c.label} ${c.keywords ?? ""}`}
                      onSelect={() => {
                        onClose();
                        c.run();
                      }}
                    >
                      <span className="flex size-8 items-center justify-center rounded-md bg-active text-secondary [&_svg]:size-4">
                        {c.icon}
                      </span>
                      <span className="flex-1">{c.label}</span>
                    </Item>
                  ))}
                </Command.Group>
              ) : !q.trim() ? (
                <div className="flex flex-col gap-2 px-3 py-8 text-center text-caption text-tertiary">
                  <span>输入片名、原名、演员或导演；中文可以用拼音首字母，例如 ddh 找到《大都会》。</span>
                  <span>
                    输入 <Kbd>&gt;</Kbd> 查看命令
                  </span>
                </div>
              ) : (
                <>
                  {groups.map((g) => (
                    <Command.Group key={g.entity} heading={groupLabel[g.entity]}>
                      {g.items.map((h) => (
                        <Item
                          key={`${h.entity}-${h.id}`}
                          value={`${h.entity}-${h.id}`}
                          onSelect={() => go(h)}
                          onPlay={h.entity === "movie" ? () => go(h, true) : undefined}
                        >
                          <Thumb hit={h} />
                          <span className="flex min-w-0 flex-1 flex-col">
                            <span className="truncate text-body text-primary">{h.title}</span>
                            {h.subtitle && (
                              <span className="truncate text-caption text-tertiary">{h.subtitle}</span>
                            )}
                          </span>
                        </Item>
                      ))}
                    </Command.Group>
                  ))}
                  {!search.isFetching && hits.length === 0 && (
                    <Command.Empty className="px-3 py-10 text-center text-body text-tertiary">
                      没有找到"{q}"相关的影片或人物
                    </Command.Empty>
                  )}
                </>
              )}
            </Command.List>
            <div className="flex items-center gap-4 border-t border-border-subtle px-4 py-2 text-caption text-tertiary">
              <span className="flex items-center gap-1.5">
                <Kbd>↑ ↓</Kbd> 选择
              </span>
              <span className="flex items-center gap-1.5">
                <Kbd>Enter</Kbd> 打开
              </span>
              <span className="flex items-center gap-1.5">
                <Kbd>Ctrl Enter</Kbd> 播放
              </span>
            </div>
          </Command>
        </D.Content>
      </D.Portal>
    </D.Root>
  );
}

function Item({
  children,
  value,
  onSelect,
  onPlay,
}: {
  children: ReactNode;
  value: string;
  onSelect: () => void;
  onPlay?: () => void;
}) {
  return (
    <Command.Item
      value={value}
      onSelect={onSelect}
      onKeyDown={(e) => {
        if (onPlay && e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
          e.preventDefault();
          onPlay();
        }
      }}
      className="flex cursor-default items-center gap-3 rounded-md px-2 py-1.5 data-[selected=true]:bg-hover"
    >
      {children}
    </Command.Item>
  );
}

function Thumb({ hit: h }: { hit: SearchHit }) {
  const round = h.entity === "person";
  return (
    <span
      className={`relative shrink-0 overflow-hidden bg-raised ${round ? "size-9 rounded-full" : "h-12 w-8 rounded-sm"}`}
      style={{ backgroundColor: h.image?.color }}
    >
      {h.image ? (
        <img src={imageUrl(h.image.id, 200)} alt="" className="size-full object-cover" />
      ) : h.entity === "collection" ? (
        <span className="flex size-full items-center justify-center text-tertiary">
          <Layers className="size-4" />
        </span>
      ) : (
        <CardFallback title={h.title} variant="initials" className="[&_span]:text-caption" />
      )}
    </span>
  );
}
