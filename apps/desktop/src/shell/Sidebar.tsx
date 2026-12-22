import {
  Button,
  ContextMenu,
  cn,
  Dialog,
  DropdownMenu,
  IconButton,
  type MenuEntry,
  ProgressBar,
  Tooltip,
  toast,
} from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useRouterState } from "@tanstack/react-router";
import {
  ChevronDown,
  ChevronRight,
  Clapperboard,
  Compass,
  Download,
  Eye,
  EyeOff,
  Film,
  FolderPlus,
  FolderSearch,
  HardDrive,
  Heart,
  History,
  Home,
  Layers,
  Loader2,
  Monitor,
  Moon,
  MoreHorizontal,
  PanelLeftClose,
  PanelLeftOpen,
  Pencil,
  RadioTower,
  RefreshCw,
  Settings,
  Sparkles,
  Sun,
  Trash2,
  Users,
  Wrench,
} from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";
import { pickFolder, rpc } from "../api/client";
import { qk, useLibraries, useSmartLists } from "../api/hooks";
import type { JobStatus, Library } from "../api/types";
import { useTaskCenter } from "../stores/taskCenter";
import { withUndo } from "../api/undo";
import { useAddLibrary } from "../components/AddLibrary";
import { ScrapeDialog } from "../components/ScrapeDialog";
import { isTauri } from "../lib/platform";
import { useUi } from "../stores/ui";

interface NavItem {
  to: string;
  label: string;
  icon: ReactNode;
  disabled?: string;
}

const primary: NavItem[] = [
  { to: "/", label: "首页", icon: <Home /> },
  { to: "/plaza", label: "广场", icon: <Compass /> },
  { to: "/movies", label: "电影", icon: <Film /> },
  { to: "/favorites", label: "收藏夹", icon: <Heart /> },
  { to: "/recent", label: "最近播放", icon: <History /> },
  { to: "/radio", label: "电台", icon: <RadioTower /> },
  { to: "/collections", label: "系列与片单", icon: <Layers /> },
  { to: "/people", label: "人物", icon: <Users /> },
  { to: "/tools", label: "工具", icon: <Wrench /> },
];

export function Sidebar({ jobs }: { jobs: JobStatus[] }) {
  const showAdd = useAddLibrary((s) => s.show);
  const activeLib = useRouterState({
    select: (s) =>
      s.location.pathname === "/movies" ? (s.location.search as { lib?: number }).lib : undefined,
  });
  const collapsed = useUi((s) => s.sidebarCollapsed);
  const toggle = useUi((s) => s.toggleSidebar);
  const theme = useUi((s) => s.theme);
  const setTheme = useUi((s) => s.setTheme);
  const path = useRouterState({ select: (s) => s.location.pathname });

  return (
    <nav
      aria-label="主导航"
      className={cn(
        "flex shrink-0 flex-col border-r border-border-subtle bg-raised transition-[width] duration-(--motion-base) ease-standard",
        collapsed ? "w-(--sidebar-collapsed-width)" : "w-(--sidebar-width)",
      )}
    >
      <div className={cn("flex h-14 items-center gap-2.5 px-4", collapsed && "justify-center px-0")}>
        <span className="flex size-7 items-center justify-center rounded-md bg-accent text-accent-contrast">
          <Clapperboard className="size-4" strokeWidth={2.25} />
        </span>
        {!collapsed && <span className="text-title tracking-tight">Cinebox</span>}
      </div>

      <div className="flex flex-1 flex-col gap-5 overflow-y-auto px-3 pb-3">
        <ul className="flex flex-col gap-0.5">
          {primary.map((item) => (
            <li key={item.to}>
              <NavLink item={item} active={isActive(item.to, path, activeLib)} collapsed={collapsed} />
            </li>
          ))}
        </ul>

        <Group title="智能合集" collapsed={collapsed}>
          <SmartListNav collapsed={collapsed} />
        </Group>

        <CollapsibleGroup title="媒体库" collapsed={collapsed} forceOpen={activeLib !== undefined}>
          <LibraryList collapsed={collapsed} activeLib={activeLib} />
          <button
            type="button"
            onClick={() => showAdd()}
            className={cn(
              "flex h-8 items-center gap-2.5 rounded-md px-2.5 text-body text-secondary hover:bg-hover hover:text-primary [&_svg]:size-4",
              collapsed && "justify-center px-0",
            )}
          >
            <FolderPlus />
            {!collapsed && "添加媒体库"}
          </button>
        </CollapsibleGroup>
      </div>

      <JobsIndicator jobs={jobs} collapsed={collapsed} />

      <div
        className={cn("flex items-center gap-1 border-t border-border-subtle p-2", collapsed && "flex-col")}
      >
        <Tooltip content={collapsed ? "展开侧栏" : "收起侧栏"} shortcut="Ctrl B" side="top">
          <IconButton label={collapsed ? "展开侧栏" : "收起侧栏"} size="sm" onClick={toggle}>
            {collapsed ? <PanelLeftOpen /> : <PanelLeftClose />}
          </IconButton>
        </Tooltip>
        {!collapsed && <div className="flex-1" />}
        <DropdownMenu
          side="top"
          align={collapsed ? "start" : "end"}
          trigger={
            <IconButton label="主题" size="sm">
              {theme === "light" ? <Sun /> : theme === "dark" ? <Moon /> : <Monitor />}
            </IconButton>
          }
          items={[
            { id: "l", type: "label", label: "外观" },
            {
              id: "system",
              type: "checkbox",
              label: "跟随系统",
              checked: theme === "system",
              onCheckedChange: () => setTheme("system"),
            },
            {
              id: "dark",
              type: "checkbox",
              label: "深色",
              checked: theme === "dark",
              onCheckedChange: () => setTheme("dark"),
            },
            {
              id: "light",
              type: "checkbox",
              label: "浅色",
              checked: theme === "light",
              onCheckedChange: () => setTheme("light"),
            },
          ]}
        />
        <Link to="/settings">
          {({ isActive }) => (
            <IconButton label="设置" size="sm" className={isActive ? "bg-active text-primary" : undefined}>
              <Settings />
            </IconButton>
          )}
        </Link>
      </div>
    </nav>
  );
}

/** 导航高亮：详情页归属到对应的列表入口（影片详情 → 电影，人物详情 → 人物） */
function isActive(to: string, path: string, activeLib?: number) {
  switch (to) {
    case "/":
      return path === "/";
    case "/plaza":
      return path === "/plaza";
    case "/movies":
      return (path === "/movies" && activeLib === undefined) || path.startsWith("/movie/");
    case "/favorites":
      return path === "/favorites";
    case "/recent":
      return path === "/recent";
    case "/collections":
      return path === "/collections" || path.startsWith("/collection/");
    case "/people":
      return path === "/people" || path.startsWith("/person/");
    default:
      return path.startsWith(to);
  }
}

function NavLink({ item, active, collapsed }: { item: NavItem; active: boolean; collapsed: boolean }) {
  const cls = cn(
    "relative flex h-9 items-center gap-3 rounded-md px-2.5 text-body font-medium transition-colors duration-(--motion-fast) [&_svg]:size-[18px] [&_svg]:shrink-0",
    active ? "bg-active text-primary" : "text-secondary hover:bg-hover hover:text-primary",
    item.disabled && "pointer-events-none opacity-40",
    collapsed && "justify-center px-0",
  );
  const content = (
    <>
      {active && <span className="absolute top-2 bottom-2 left-0 w-[3px] rounded-full bg-accent" />}
      {item.icon}
      {!collapsed && <span className="flex-1 truncate">{item.label}</span>}
      {!collapsed && item.disabled && <span className="text-micro text-tertiary">即将推出</span>}
    </>
  );
  const link = item.disabled ? (
    <span className={cls} aria-disabled>
      {content}
    </span>
  ) : (
    <Link to={item.to} className={cls}>
      {content}
    </Link>
  );
  return collapsed ? (
    <Tooltip content={item.disabled ? `${item.label}（${item.disabled}）` : item.label} side="right">
      {link}
    </Tooltip>
  ) : (
    link
  );
}

function Group({ title, collapsed, children }: { title: string; collapsed: boolean; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-0.5">
      {collapsed ? (
        <div className="mx-2 mb-1 h-px bg-border-subtle" />
      ) : (
        <div className="px-2.5 pb-1 text-body font-medium text-tertiary">{title}</div>
      )}
      {children}
    </div>
  );
}

/** 可折叠分组：默认收起，点击标题展开/收起 */
function CollapsibleGroup({
  title,
  collapsed,
  forceOpen,
  children,
}: {
  title: string;
  collapsed: boolean;
  forceOpen?: boolean;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (forceOpen) setOpen(true);
  }, [forceOpen]);
  if (collapsed) {
    return (
      <div className="flex flex-col gap-0.5">
        <div className="mx-2 mb-1 h-px bg-border-subtle" />
        {children}
      </div>
    );
  }
  return (
    <div className="flex flex-col gap-0.5">
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
        className="flex items-center gap-1 rounded-md px-2.5 pb-1 text-body font-medium text-tertiary hover:text-secondary"
      >
        {open ? <ChevronDown className="size-4" /> : <ChevronRight className="size-4" />}
        <span>{title}</span>
      </button>
      {open && children}
    </div>
  );
}

function EmptyHint({
  collapsed,
  icon,
  children,
}: {
  collapsed: boolean;
  icon: ReactNode;
  children: ReactNode;
}) {
  if (collapsed) return null;
  return (
    <div className="flex gap-2.5 px-2.5 py-1.5 text-caption text-tertiary [&_svg]:mt-0.5 [&_svg]:size-3.5 [&_svg]:shrink-0">
      {icon}
      <span>{children}</span>
    </div>
  );
}

function LibraryList({ collapsed, activeLib }: { collapsed: boolean; activeLib?: number }) {
  const libs = useLibraries();
  const qc = useQueryClient();
  const navigate = useNavigate();
  const [deleting, setDeleting] = useState<Library | null>(null);
  const [purgeMeta, setPurgeMeta] = useState(false);
  const [scraping, setScraping] = useState<Library | null>(null);
  const [openMenu, setOpenMenu] = useState<number | null>(null);
  const removeLibrary = async () => {
    if (!deleting) return;
    const target = deleting;
    try {
      const res = await rpc<{ purged: boolean; removedFiles: number }>("libraries.delete", {
        id: target.id,
        purgeMetadata: purgeMeta,
      });
      qc.invalidateQueries();
      if (activeLib === target.id) navigate({ to: "/movies" });
      setDeleting(null);
      toast(purgeMeta ? `已移除媒体库“${target.name}”并清除元数据` : `已移除媒体库“${target.name}”`, {
        description: purgeMeta
          ? `已清除电影记录、刮削数据和缓存图片${res.removedFiles ? `（${res.removedFiles} 个文件）` : ""}，硬盘上的视频文件不受影响。`
          : "电影记录、刮削数据和图片已保留，重新添加同一文件夹可恢复。",
      });
    } catch (e) {
      toast.error((e as Error).message);
    }
  };
  if (!libs.data?.length) {
    return (
      <EmptyHint collapsed={collapsed} icon={<HardDrive />}>
        还没有媒体库
      </EmptyHint>
    );
  }
  const scanSub = async (l: Library) => {
    const root = l.folders[0]?.path;
    // 桌面应用用系统对话框选择；浏览器开发模式没有对话框，改为输入路径
    const path = isTauri
      ? await pickFolder(root, `选择“${l.name}”中要扫描的文件夹`)
      : window.prompt("要扫描的子文件夹路径", root ?? "");
    if (!path) return;
    try {
      await rpc("libraries.scanPath", { path });
      toast("正在扫描子文件夹", { description: path });
    } catch (e) {
      toast.error((e as Error).message);
    }
  };
  const toggle = async (l: Library) => {
    try {
      await rpc("libraries.setEnabled", { id: l.id, enabled: !l.enabled });
      // 影片、人物、系列、搜索、首页都受影响
      qc.invalidateQueries();
      toast(l.enabled ? `已禁用“${l.name}”` : `已启用“${l.name}”`, {
        description: l.enabled ? "其中的影片和只出现在这个库里的人物已隐藏，数据保留。" : undefined,
      });
    } catch (e) {
      toast.error((e as Error).message);
    }
  };
  const menu = (l: Library): MenuEntry[] => [
    ...(l.enabled
      ? [
          {
            id: "scan",
            label: "重新扫描",
            icon: <RefreshCw />,
            onSelect: () => rpc("libraries.scan", { id: l.id }),
          },
          { id: "scanSub", label: "扫描子文件夹…", icon: <FolderSearch />, onSelect: () => scanSub(l) },
          { id: "scrape", label: "刮削整个库…", icon: <Download />, onSelect: () => setScraping(l) },
          { id: "s0", type: "separator" as const },
        ]
      : []),
    l.enabled
      ? { id: "disable", label: "禁用媒体库", icon: <EyeOff />, onSelect: () => toggle(l) }
      : { id: "enable", label: "启用媒体库", icon: <Eye />, onSelect: () => toggle(l) },
    {
      id: "rename",
      label: "重命名",
      icon: <Pencil />,
      onSelect: async () => {
        const name = window.prompt("媒体库名称", l.name)?.trim();
        if (name && name !== l.name) {
          await rpc("libraries.rename", { id: l.id, name });
          qc.invalidateQueries({ queryKey: qk.libraries });
        }
      },
    },
    { id: "s", type: "separator" },
    { id: "del", label: "移除媒体库", icon: <Trash2 />, danger: true, onSelect: () => { setPurgeMeta(false); setDeleting(l); } },
  ];
  return (
    <>
      {libs.data.map((l) => {
        const offline = l.folders.length > 0 && l.folders.every((f) => !f.online);
        const active = activeLib === l.id;
        const link = (
          <Link
            to="/movies"
            search={{ lib: l.id }}
            className={cn(
              "group/lib relative flex h-8 items-center gap-2.5 rounded-md px-2.5 text-body transition-colors [&>svg]:size-4 [&>svg]:shrink-0",
              active ? "bg-active text-primary" : "text-secondary hover:bg-hover hover:text-primary",
              !l.enabled && "opacity-50",
              collapsed && "justify-center px-0",
            )}
            title={`${l.enabled ? "" : "（已禁用）"}${l.folders.map((f) => f.path).join("\n")}`}
          >
            {active && <span className="absolute top-2 bottom-2 left-0 w-[3px] rounded-full bg-accent" />}
            <HardDrive className={cn(offline && "text-danger")} />
            {!collapsed && (
              <>
                <span className="flex-1 truncate">{l.name}</span>
                <span className="relative flex h-5 min-w-5 shrink-0 items-center justify-end">
                  <span
                    className={cn(
                      "tabular text-caption text-tertiary",
                      openMenu === l.id ? "invisible" : "group-hover/lib:invisible",
                    )}
                  >
                    {l.enabled ? l.itemCount : "已禁用"}
                  </span>
                  <DropdownMenu
                    align="end"
                    onOpenChange={(open) =>
                      setOpenMenu((cur) => (open ? l.id : cur === l.id ? null : cur))
                    }
                    trigger={
                      <button
                        type="button"
                        aria-label="媒体库操作"
                        onClick={(e) => e.preventDefault()}
                        className={cn(
                          "absolute inset-y-0 right-0 flex size-5 items-center justify-center rounded-sm text-tertiary",
                          "opacity-0 pointer-events-none group-hover/lib:pointer-events-auto group-hover/lib:opacity-100",
                          "hover:bg-active hover:text-primary focus-visible:pointer-events-auto focus-visible:opacity-100",
                          openMenu === l.id && "pointer-events-auto opacity-100",
                        )}
                      >
                        <MoreHorizontal className="size-3.5" />
                      </button>
                    }
                    items={menu(l)}
                  />
                </span>
              </>
            )}
          </Link>
        );
        return (
          <ContextMenu key={l.id} items={() => menu(l)}>
            {collapsed ? (
              <Tooltip content={l.name} side="right">
                {link}
              </Tooltip>
            ) : (
              link
            )}
          </ContextMenu>
        );
      })}
      {scraping && (
        <ScrapeDialog
          mode="library"
          library={{ id: scraping.id, name: scraping.name }}
          onClose={() => setScraping(null)}
        />
      )}
      {deleting && (
        <Dialog
          open
          onOpenChange={(o) => !o && setDeleting(null)}
          title={`移除媒体库“${deleting.name}”？`}
          description={
            purgeMeta
              ? "将永久删除这个媒体库的所有元数据和本地缓存图片，操作无法撤销。硬盘上的视频文件不会被删除。"
              : `将把其中的 ${deleting.itemCount} 部影片从侧栏隐藏，硬盘上的视频文件不会被删除。电影记录、观看记录、刮削数据和缓存图片都会保留，之后重新添加同一文件夹可恢复。`
          }
          width={470}
          footer={
            <>
              <Button variant="ghost" onClick={() => setDeleting(null)}>
                取消
              </Button>
              <Button
                variant="danger"
                className="bg-danger text-white hover:brightness-110"
                onClick={() => void removeLibrary()}
              >
                {purgeMeta ? "移除并清除" : "移除"}
              </Button>
            </>
          }
        >
          <label
            className={cn(
              "flex cursor-pointer items-start gap-2.5 rounded-md border p-3 text-body transition-colors",
              purgeMeta ? "border-danger/50 bg-danger-soft/50" : "border-border-subtle bg-raised hover:bg-hover",
            )}
          >
            <input
              type="checkbox"
              checked={purgeMeta}
              onChange={(e) => setPurgeMeta(e.target.checked)}
              className="mt-0.5 size-4 accent-[var(--danger)]"
            />
            <span>
              同时清除元数据与缓存
              <span className="mt-1 block text-caption text-tertiary">
                包括这个库的电影记录、观看记录、高光时刻、刮削数据、海报/背景/剧照/截图以及缩略图缓存。勾选后无法恢复。
              </span>
            </span>
          </label>
        </Dialog>
      )}
    </>
  );
}

/** 侧栏底部的后台任务状态：扫描进度、图片处理进度、完成摘要 */
function JobsIndicator({ jobs, collapsed }: { jobs: JobStatus[]; collapsed: boolean }) {
  const showTaskCenter = useTaskCenter((s) => s.show);
  const running = jobs.filter((j) => j.running);
  const scan = jobs.find((j) => j.kind === "scan");
  const shown = running[0] ?? (scan && Date.now() - scan.startedAt < 15_000 ? scan : undefined);
  if (!shown) return null;
  const pct = shown.total > 0 ? shown.done / shown.total : undefined;
  if (collapsed) {
    return (
      <button
        type="button"
        className="flex justify-center pb-2"
        title={`${shown.phase}${shown.message ? `：${shown.message}` : ""}（点击打开任务中心）`}
        onClick={showTaskCenter}
      >
        {shown.running ? (
          <Loader2 className="size-4 animate-spin text-accent" />
        ) : (
          <RefreshCw className="size-4 text-tertiary" />
        )}
      </button>
    );
  }
  return (
    <div
      role="button"
      tabIndex={0}
      onClick={showTaskCenter}
      onKeyDown={(e) => e.key === "Enter" && showTaskCenter()}
      title="点击打开任务中心"
      className="mx-3 mb-2 flex cursor-default flex-col gap-1.5 rounded-md border border-border-subtle bg-sunken px-3 py-2.5 text-left outline-none transition-colors hover:border-border-strong focus-visible:border-accent"
    >
      <div className="flex items-center gap-2 text-caption">
        {shown.running ? (
          <Loader2 className="size-3.5 shrink-0 animate-spin text-accent" />
        ) : (
          <RefreshCw className="size-3.5 shrink-0 text-tertiary" />
        )}
        <span className="min-w-0 flex-1 truncate font-medium text-primary" title={shown.phase}>
          {shown.phase}
        </span>
        {shown.running && pct !== undefined && (
          <span className="tabular text-tertiary">{Math.round(pct * 100)}%</span>
        )}
        {shown.running && (shown.kind === "scan" || shown.kind === "scrape") && (
          <button
            type="button"
            className="text-tertiary hover:text-danger"
            onClick={(e) => {
              e.stopPropagation();
              rpc(shown.kind === "scan" ? "jobs.cancelScan" : "scrape.cancel");
            }}
            title="取消扫描"
          >
            取消
          </button>
        )}
      </div>
      {shown.running && pct !== undefined && <ProgressBar value={pct} />}
      {shown.message && (
        <div className="truncate text-micro text-tertiary" title={shown.message}>
          {shown.message}
        </div>
      )}
      {running.length > 1 && (
        <div className="text-micro text-tertiary">另有 {running.length - 1} 个任务进行中 · 点击查看任务中心</div>
      )}
    </div>
  );
}

/** 侧栏里的智能合集：点击进入电影页并套用保存的筛选条件 */
function SmartListNav({ collapsed }: { collapsed: boolean }) {
  const lists = useSmartLists();
  const qc = useQueryClient();
  const current = useRouterState({
    select: (s) =>
      s.location.pathname === "/movies" ? (s.location.search as { smart?: number }).smart : undefined,
  });
  if (!lists.data?.length) {
    return (
      <EmptyHint collapsed={collapsed} icon={<Sparkles />}>
        在电影页设置筛选条件后可保存为智能合集
      </EmptyHint>
    );
  }
  return (
    <>
      {lists.data.map((l) => {
        const active = current === l.id;
        const link = (
          <Link
            to="/movies"
            search={{
              smart: l.id,
              f: l.filter.f as never,
              lib: l.filter.lib,
              sort: (l.sort ?? undefined) as never,
            }}
            className={cn(
              "relative flex h-8 items-center gap-2.5 rounded-md px-2.5 text-body transition-colors [&>svg]:size-4 [&>svg]:shrink-0",
              active ? "bg-active text-primary" : "text-secondary hover:bg-hover hover:text-primary",
              collapsed && "justify-center px-0",
            )}
          >
            {active && <span className="absolute top-2 bottom-2 left-0 w-[3px] rounded-full bg-accent" />}
            <Sparkles />
            {!collapsed && <span className="flex-1 truncate">{l.name}</span>}
          </Link>
        );
        return (
          <ContextMenu
            key={l.id}
            items={[
              {
                id: "rename",
                label: "重命名",
                icon: <Pencil />,
                onSelect: async () => {
                  const name = window.prompt("智能合集名称", l.name)?.trim();
                  if (name && name !== l.name) {
                    await rpc("smartLists.save", { id: l.id, name, filter: l.filter, sort: l.sort });
                    qc.invalidateQueries({ queryKey: ["smartLists"] });
                  }
                },
              },
              {
                id: "del",
                label: "删除",
                icon: <Trash2 />,
                danger: true,
                onSelect: () =>
                  withUndo(qc, `已删除智能合集“${l.name}”`, () => rpc("smartLists.delete", { id: l.id })),
              },
            ]}
          >
            {collapsed ? (
              <Tooltip content={l.name} side="right">
                {link}
              </Tooltip>
            ) : (
              link
            )}
          </ContextMenu>
        );
      })}
    </>
  );
}
