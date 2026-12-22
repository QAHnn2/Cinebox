import { builtinTemplates, TemplateCard } from "@cinebox/card-engine";
import {
  Button,
  ConfirmDialog,
  cn,
  formatBytes,
  Input,
  type MovieCardData,
  Segmented,
  Slider,
  toast,
} from "@cinebox/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Check,
  Database,
  Download,
  Eye,
  FileVideo,
  FolderInput,
  FolderPlus,
  HardDrive,
  LayoutTemplate,
  Monitor,
  Moon,
  Network,
  Palette,
  Play,
  RefreshCw,
  Search,
  Sun,
} from "lucide-react";
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { pickFolder, rpc, setDataDir } from "../api/client";
import { qk, useHome, useLibraries, useNsfw, usePlayerSettings, useRemoteShares } from "../api/hooks";
import type { PlayerSettings } from "../api/types";
import { useAddLibrary } from "../components/AddLibrary";
import { RemoteSharesPanel } from "../components/RemoteShares";
import { ScraperSettings } from "../components/ScraperSettings";
import { toMovieCardData } from "../lib/cards";
import { isTauri } from "../lib/platform";
import { useScrollContainer } from "../shell/scroll";
import { type ThemePref, useUi } from "../stores/ui";

interface SettingsNavItem {
  id: string;
  num: string;
  group: string;
  label: string;
  icon: ReactNode;
  status?: string;
  content: ReactNode;
}

export function Settings() {
  const { theme } = useUi();
  const libs = useLibraries();
  const remotes = useRemoteShares();
  const player = usePlayerSettings();
  const nsfw = useNsfw();
  const [active, setActive] = useState("appearance");
  const [query, setQuery] = useState("");
  const lockUntil = useRef(0);
  const scrollRaf = useRef<number | null>(null);
  const scrollContainer = useScrollContainer();

  const themeLabel = theme === "system" ? "跟随系统" : theme === "dark" ? "深色" : "浅色";
  const playerLabel =
    player.data?.kind === "system"
      ? "系统默认"
      : player.data?.kind === "custom"
        ? "指定播放器"
        : player.data?.kind === "ask"
          ? "每次询问"
          : "内置播放器";

  const sections = useMemo<SettingsNavItem[]>(
    () => [
      {
        id: "appearance",
        num: "01",
        group: "基础",
        label: "外观",
        icon: <Palette />,
        status: themeLabel,
        content: <AppearanceSection />,
      },
      {
        id: "card-style",
        num: "02",
        group: "基础",
        label: "卡片样式",
        icon: <LayoutTemplate />,
        content: <CardStyleSection />,
      },
      {
        id: "libraries",
        num: "03",
        group: "基础",
        label: "媒体库",
        icon: <HardDrive />,
        status: `${libs.data?.length ?? 0} 个`,
        content: <LibrariesSection />,
      },
      {
        id: "remotes",
        num: "04",
        group: "基础",
        label: "网络共享",
        icon: <Network />,
        status:
          remotes.data && remotes.data.length > 0
            ? `${remotes.data.filter((r) => r.mounted).length}/${remotes.data.length} 已连接`
            : "未配置",
        content: (
          <Section title="网络共享">
            <RemoteSharesPanel />
          </Section>
        ),
      },
      {
        id: "content",
        num: "05",
        group: "内容与播放",
        label: "内容偏好",
        icon: <Eye />,
        status: nsfw.data ? "NSFW 开启" : "隐藏 NSFW",
        content: <ContentPreferencesSection />,
      },
      {
        id: "player",
        num: "06",
        group: "内容与播放",
        label: "播放",
        icon: <Play />,
        status: playerLabel,
        content: <PlayerSection />,
      },
      {
        id: "scraper",
        num: "07",
        group: "内容与播放",
        label: "刮削器",
        icon: <Download />,
        content: (
          <Section title="刮削器">
            <ScraperSettings />
          </Section>
        ),
      },
      {
        id: "video-info",
        num: "08",
        group: "系统",
        label: "视频信息",
        icon: <FileVideo />,
        content: <VideoInfoSection />,
      },
      {
        id: "about",
        num: "09",
        group: "系统",
        label: "数据与关于",
        icon: <Database />,
        content: <AboutSection />,
      },
    ],
    [themeLabel, playerLabel, libs.data?.length, remotes.data, nsfw.data],
  );

  const q = query.trim().toLowerCase();
  const filtered = useMemo(
    () =>
      q
        ? sections.filter((s) => s.label.toLowerCase().includes(q) || s.num.includes(q) || s.id.includes(q))
        : sections,
    [sections, q],
  );
  const current = sections.find((s) => s.id === active) ?? sections[0]!;

  // 左侧导航是锚点：点击平滑滚动到右侧对应设置区域
  const scrollToSection = (id: string) => {
    setActive(id);
    lockUntil.current = Date.now() + 700;
    document.getElementById(`settings-sec-${id}`)?.scrollIntoView({ behavior: "smooth", block: "start" });
  };

  // 滚动时同步高亮当前可见的设置分区（Scroll Spy）
  useEffect(() => {
    const main = scrollContainer.current ?? document.querySelector<HTMLElement>("main");
    if (!main) return;
    const update = () => {
      if (Date.now() < lockUntil.current) return;
      const top = main.getBoundingClientRect().top;
      let cur = sections[0]!.id;
      for (const s of sections) {
        const el = document.getElementById(`settings-sec-${s.id}`);
        if (el && el.getBoundingClientRect().top - top <= 120) cur = s.id;
      }
      if (main.scrollTop + main.clientHeight >= main.scrollHeight - 4) {
        cur = sections[sections.length - 1]!.id;
      }
      setActive((prev) => (prev === cur ? prev : cur));
    };
    const onScroll = () => {
      if (scrollRaf.current != null) return;
      scrollRaf.current = requestAnimationFrame(() => {
        scrollRaf.current = null;
        update();
      });
    };
    main.addEventListener("scroll", onScroll, { passive: true });
    update();
    return () => {
      main.removeEventListener("scroll", onScroll);
      if (scrollRaf.current != null) {
        cancelAnimationFrame(scrollRaf.current);
        scrollRaf.current = null;
      }
    };
  }, [sections, scrollContainer]);

  // 搜索后若当前分组被过滤掉，仍保留右侧内容；点击结果即可滚动过去
  const groups: { name: string; items: SettingsNavItem[] }[] = [];
  for (const item of filtered) {
    const g = groups.find((x) => x.name === item.group);
    if (g) g.items.push(item);
    else groups.push({ name: item.group, items: [item] });
  }

  return (
    <div className="flex items-start gap-7 px-8 py-6 pb-16">
      <aside className="sticky top-6 max-h-[calc(100vh-4.5rem)] w-64 shrink-0 overflow-y-auto rounded-2xl border border-border-subtle bg-raised/80 p-3 shadow-[0_18px_50px_-30px_rgba(0,0,0,0.75)] backdrop-blur">
        <div className="flex items-center gap-2.5 px-1.5 pt-1 pb-2.5">
          <span className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-accent-soft text-accent">
            <Palette className="size-4" />
          </span>
          <div className="min-w-0">
            <div className="text-body font-semibold text-primary">设置中心</div>
            <div className="text-micro tracking-[0.16em] text-tertiary">
              LOCAL FIRST · {sections.length} SECTIONS
            </div>
          </div>
        </div>
        <label className="mb-3 flex h-8 items-center gap-2 rounded-lg border border-border-subtle bg-sunken px-2.5 text-caption text-tertiary focus-within:border-accent/50">
          <Search className="size-3.5 shrink-0" />
          <input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="搜索设置…"
            className="min-w-0 flex-1 bg-transparent text-body text-primary outline-none placeholder:text-tertiary"
          />
        </label>
        <nav aria-label="设置分组" className="flex flex-col gap-3">
          {groups.map((group) => (
            <div key={group.name} className="flex flex-col gap-0.5">
              <div className="px-2 pt-1 pb-1 text-micro font-medium text-tertiary">{group.name}</div>
              {group.items.map((s) => {
                const on = s.id === active;
                return (
                  <button
                    key={s.id}
                    type="button"
                    onClick={() => scrollToSection(s.id)}
                    className={cn(
                      "relative flex h-9 items-center gap-2.5 rounded-lg px-2 text-left text-body transition-colors",
                      on
                        ? "bg-accent-soft text-primary ring-1 ring-accent/25"
                        : "text-secondary hover:bg-hover hover:text-primary",
                    )}
                  >
                    {on && <span className="absolute top-2 bottom-2 left-0 w-[3px] rounded-full bg-accent" />}
                    <span
                      className={cn("tabular w-5 shrink-0 text-micro", on ? "text-accent" : "text-tertiary")}
                    >
                      {s.num}
                    </span>
                    <span
                      className={cn(
                        "flex size-6 shrink-0 items-center justify-center rounded-md [&_svg]:size-3.5",
                        on ? "bg-accent/15 text-accent" : "bg-active/70 text-tertiary",
                      )}
                    >
                      {s.icon}
                    </span>
                    <span className="min-w-0 flex-1 truncate">{s.label}</span>
                    {s.status && (
                      <span className="max-w-20 shrink-0 truncate text-micro text-tertiary">{s.status}</span>
                    )}
                  </button>
                );
              })}
            </div>
          ))}
          {filtered.length === 0 && (
            <div className="px-2 py-6 text-center text-caption text-tertiary">没有匹配的设置项</div>
          )}
        </nav>
      </aside>

      <div className="flex min-w-0 max-w-3xl flex-1 flex-col gap-8">
        <div className="sticky top-0 z-10 -mx-1 flex items-center gap-2 bg-gradient-to-b from-base via-base/95 to-transparent px-1 pt-1 pb-3 text-caption text-tertiary backdrop-blur-sm">
          <span>设置</span>
          <span className="text-border-strong">/</span>
          <span className="tabular text-secondary">{current.num}</span>
          <span className="font-medium text-primary">{current.label}</span>
        </div>
        {sections.map((s) => (
          <section key={s.id} id={`settings-sec-${s.id}`} className="scroll-mt-16">
            {s.content}
          </section>
        ))}
      </div>
    </div>
  );
}

function AppearanceSection() {
  const { theme, setTheme, cardWidth, setCardWidth } = useUi();
  return (
    <Section title="外观">
      <Row label="主题" hint="深色主题为默认，适合观影环境">
        <Segmented<ThemePref>
          value={theme}
          onValueChange={setTheme}
          options={[
            { value: "system", label: "跟随系统", icon: <Monitor /> },
            { value: "dark", label: "深色", icon: <Moon /> },
            { value: "light", label: "浅色", icon: <Sun /> },
          ]}
        />
      </Row>
      <Row label="海报卡大小" hint="也可以在海报墙中按 Ctrl + = / Ctrl + - 调整">
        <div className="flex items-center gap-3">
          <Slider
            label="海报卡大小"
            value={cardWidth}
            min={120}
            max={280}
            step={4}
            onValueChange={setCardWidth}
            className="w-40"
          />
          <span className="tabular w-12 text-caption text-secondary">{cardWidth}px</span>
        </div>
      </Row>
    </Section>
  );
}

function LibrariesSection() {
  const libs = useLibraries();
  const show = useAddLibrary((s) => s.show);
  return (
    <Section
      title="媒体库"
      action={
        <Button size="sm" variant="outline" icon={<FolderPlus />} onClick={() => show()}>
          添加
        </Button>
      }
    >
      {!libs.data?.length ? (
        <Row label="还没有媒体库" hint="添加存放电影的文件夹后，Cinebox 会自动扫描。">
          <span />
        </Row>
      ) : (
        libs.data.map((l) => (
          <div key={l.id} className="flex items-start gap-4 px-5 py-4">
            <HardDrive className="mt-0.5 size-4 shrink-0 text-tertiary" />
            <div className="flex min-w-0 flex-1 flex-col gap-1">
              <div className="flex items-center gap-2">
                <span className="text-body font-medium">{l.name}</span>
                <span className="tabular text-caption text-tertiary">
                  {l.enabled ? `${l.itemCount} 部` : "已禁用"}
                </span>
              </div>
              {l.folders.map((f) => (
                <div key={f.id} className="flex items-center gap-2 text-caption">
                  <span
                    className={
                      f.online ? "size-1.5 rounded-full bg-success" : "size-1.5 rounded-full bg-danger"
                    }
                    title={f.online ? "可访问" : "不可访问"}
                  />
                  <span className="selectable truncate text-secondary">{f.path}</span>
                  {f.lastScanAt && (
                    <span className="shrink-0 text-tertiary">
                      · {new Date(f.lastScanAt).toLocaleString()}
                    </span>
                  )}
                </div>
              ))}
            </div>
            <WatchToggle libraryId={l.id} on={l.folders.every((f) => f.watch)} />
            <Button
              size="sm"
              variant="ghost"
              icon={<RefreshCw />}
              onClick={() =>
                rpc("libraries.scan", { id: l.id })
                  .then(() => toast(`正在扫描“${l.name}”`))
                  .catch((e) => toast.error((e as Error).message))
              }
            >
              扫描
            </Button>
          </div>
        ))
      )}
    </Section>
  );
}

function ContentPreferencesSection() {
  const qc = useQueryClient();
  const nsfw = useNsfw();
  const enabled = nsfw.data ?? false;
  const toggle = async () => {
    const next = !enabled;
    try {
      await rpc("settings.nsfw.set", { enabled: next });
      qc.invalidateQueries({ queryKey: qk.nsfw });
      qc.invalidateQueries({ queryKey: ["scrapers"] });
      toast(next ? "已开启 NSFW 内容" : "已隐藏 NSFW 内容");
    } catch (e) {
      toast.error((e as Error).message);
    }
  };
  return (
    <Section title="内容偏好">
      <Row
        label="NSFW 内容"
        hint="关闭时，成人向刮削器（JavBus、JavDB、Jav321、AVWIKI、FC2）会在设置页隐藏且不参与刮削；开启后才会展示并允许启用。不影响 IMDb、TMDB 等普通刮削器，也不影响已入库的影片和封面。"
      >
        <button
          type="button"
          role="switch"
          aria-checked={enabled}
          onClick={toggle}
          className="flex h-7 shrink-0 items-center gap-2 rounded-md px-2 text-caption text-secondary hover:bg-hover"
        >
          <span
            className={cn(
              "relative h-4 w-7 rounded-full transition-colors",
              enabled ? "bg-accent" : "bg-active",
            )}
          >
            <span
              className={cn(
                "absolute top-0.5 size-3 rounded-full bg-white transition-[left]",
                enabled ? "left-3.5" : "left-0.5",
              )}
            />
          </span>
          {enabled ? "开启" : "关闭"}
        </button>
      </Row>
    </Section>
  );
}

function PlayerSection() {
  const qc = useQueryClient();
  const q = usePlayerSettings();
  const [draft, setDraft] = useState<PlayerSettings | null>(null);
  const detailHighlightPreview = useUi((s) => s.detailHighlightPreview);
  const setDetailHighlightPreview = useUi((s) => s.setDetailHighlightPreview);
  useEffect(() => {
    if (q.data && !draft) setDraft(q.data);
  }, [q.data, draft]);
  if (!draft) return null;
  const save = async (s: PlayerSettings) => {
    setDraft(s);
    await rpc("settings.player.set", s).catch((e) => toast.error((e as Error).message));
    qc.invalidateQueries({ queryKey: qk.player });
  };
  return (
    <Section title="播放">
      <Row
        label="播放器"
        hint="决定点击播放时使用哪个播放器；内置播放器使用 VLC 内核，可记录并跳转电影高光时刻"
      >
        <Segmented
          value={draft.kind}
          onValueChange={(kind) => save({ ...draft, kind })}
          options={[
            { value: "builtin", label: "内置播放器" },
            { value: "system", label: "系统默认" },
            { value: "custom", label: "指定播放器" },
            { value: "ask", label: "每次询问" },
          ]}
        />
      </Row>
      {draft.kind === "ask" && (
        <div className="px-5 py-4 text-caption text-tertiary">
          每次点击播放时会弹窗选择播放器：内置播放器、系统默认播放器；如果已配置指定播放器路径，也会出现在选项里。
        </div>
      )}
      {draft.kind === "builtin" && (
        <div className="flex flex-col gap-3 px-5 py-4">
          <label className="flex flex-col gap-1.5">
            <span className="text-caption text-secondary">VLC 安装目录 / vlc.exe 路径（留空自动检测）</span>
            <Input
              value={draft.vlcPath ?? ""}
              placeholder="C:\Program Files\VideoLAN\VLC"
              onChange={(e) => setDraft({ ...draft, vlcPath: e.target.value })}
              onBlur={() => save(draft)}
            />
          </label>
          <div className="text-caption text-tertiary">
            需要安装 64 位 VLC。内置播放器支持记录电影高光时刻：播放时按 <code>M</code> 或右键标记，
            <code>PageUp</code> / <code>PageDown</code>{" "}
            在相邻高光间跳转，也可以在影片详情页直接点击高光时间点开始播放。
          </div>
        </div>
      )}
      <Row
        label="详情页精彩瞬间预览"
        hint="影片设置了高光时刻时，详情页右侧会随机播放一个瞬间，默认打开声音；关闭后不再自动播放。"
      >
        <button
          type="button"
          role="switch"
          aria-checked={detailHighlightPreview}
          onClick={() => setDetailHighlightPreview(!detailHighlightPreview)}
          className="flex h-7 shrink-0 items-center gap-2 rounded-md px-2 text-caption text-secondary hover:bg-hover"
        >
          <span
            className={cn(
              "relative h-4 w-7 rounded-full transition-colors",
              detailHighlightPreview ? "bg-accent" : "bg-active",
            )}
          >
            <span
              className={cn(
                "absolute top-0.5 size-3 rounded-full bg-white transition-[left]",
                detailHighlightPreview ? "left-3.5" : "left-0.5",
              )}
            />
          </span>
          {detailHighlightPreview ? "开启" : "关闭"}
        </button>
      </Row>
      {draft.kind === "custom" && (
        <div className="flex flex-col gap-3 px-5 py-4">
          <label className="flex flex-col gap-1.5">
            <span className="text-caption text-secondary">播放器程序路径</span>
            <Input
              value={draft.path ?? ""}
              placeholder="C:\Program Files\DAUM\PotPlayer\PotPlayerMini64.exe"
              onChange={(e) => setDraft({ ...draft, path: e.target.value })}
              onBlur={() => save(draft)}
            />
          </label>
          <label className="flex flex-col gap-1.5">
            <span className="text-caption text-secondary">
              参数（<code>{"{files}"}</code> 为全部文件，分段影片会依次传入；<code>{"{file}"}</code>{" "}
              为第一个文件）
            </span>
            <Input
              value={draft.args ?? ""}
              placeholder="{files}"
              onChange={(e) => setDraft({ ...draft, args: e.target.value })}
              onBlur={() => save(draft)}
            />
          </label>
          <div className="text-caption text-tertiary">
            常用：mpv 用 <code>--fs {"{files}"}</code>；VLC 用 <code>--fullscreen {"{files}"}</code>
            ；PotPlayer 用 <code>{"{files}"}</code>
          </div>
        </div>
      )}
    </Section>
  );
}

function AboutSection() {
  const info = useQuery({
    queryKey: ["settings", "info"],
    queryFn: () => rpc<{ version: string; dataDir: string; database: string }>("app.info"),
  });
  const [confirm, setConfirm] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [backupBusy, setBackupBusy] = useState(false);
  const backupNow = async () => {
    setBackupBusy(true);
    try {
      const r = await rpc<{ path: string; size: number }>("settings.backup.create");
      toast.success(`已备份数据库（${formatBytes(r.size)}）`, { description: r.path });
    } catch (e) {
      toast.error((e as Error).message);
    } finally {
      setBackupBusy(false);
    }
  };
  const choose = async () => {
    const p = isTauri ? await pickFolder(undefined, "选择新的数据目录（空文件夹）") : null;
    if (!isTauri) return toast.error("浏览器开发模式不支持更换数据目录，请在桌面应用中操作");
    if (p) setConfirm(p);
  };
  const apply = async () => {
    if (!confirm) return;
    setBusy(true);
    try {
      await setDataDir(confirm); // 成功后应用自动重启
    } catch (e) {
      toast.error((e as Error).message);
      setBusy(false);
    }
  };
  return (
    <Section title="数据">
      <div className="flex items-center gap-6 px-5 py-4">
        <div className="min-w-0 flex-1">
          <div className="text-body font-medium">数据目录</div>
          <div className="text-caption text-tertiary">
            数据库、海报缩略图与缓存全部存放在这个文件夹里，可整体备份或迁移。视频旁边的文件只读，不会被修改。
          </div>
          {info.data && (
            <div
              className="selectable mt-1.5 truncate font-mono text-caption text-secondary"
              title={info.data.dataDir}
            >
              {info.data.dataDir}
            </div>
          )}
        </div>
        <Button variant="outline" icon={<FolderInput />} onClick={choose}>
          更换…
        </Button>
      </div>
      <Row
        label="数据库备份"
        hint="启动时每天自动备份一次并保留最近 7 份；也可以手动立即备份。备份保存在数据目录的 backups 文件夹，恢复前请先退出 Cinebox。"
      >
        <Button variant="outline" icon={<Download />} disabled={backupBusy} onClick={backupNow}>
          {backupBusy ? "正在备份…" : "立即备份"}
        </Button>
      </Row>
      <Row label="版本" hint="M1 · 扫描与浏览">
        <span className="tabular text-body text-secondary">{info.data?.version ?? "—"}</span>
      </Row>
      {confirm && (
        <ConfirmDialog
          open
          onOpenChange={(o) => !o && !busy && setConfirm(null)}
          title="更换数据目录？"
          description={`将把当前的数据库与图片缓存复制到“${confirm}”，然后重启 Cinebox。原目录保留不动，确认新目录正常后可以手动删除。若所选文件夹里已有 Cinebox 数据，则直接改用它。`}
          confirmLabel={busy ? "正在复制…" : "复制并重启"}
          onConfirm={apply}
        />
      )}
    </Section>
  );
}

function Section({ title, action, children }: { title: string; action?: ReactNode; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-1">
      <div className="flex items-center pb-2">
        <h2 className="flex-1 text-title">{title}</h2>
        {action}
      </div>
      <div className="divide-y divide-border-subtle rounded-lg border border-border-subtle bg-raised">
        {children}
      </div>
    </section>
  );
}

function Row({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <div className="flex items-center gap-6 px-5 py-4">
      <div className="flex-1">
        <div className="text-body font-medium">{label}</div>
        {hint && <div className="text-caption text-tertiary">{hint}</div>}
      </div>
      {children}
    </div>
  );
}

export { formatBytes };

function WatchToggle({ libraryId, on }: { libraryId: number; on: boolean }) {
  const qc = useQueryClient();
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      title="文件夹中有新增、删除、改名时自动扫描。网络文件夹默认关闭。"
      onClick={async () => {
        await rpc("libraries.setWatch", { id: libraryId, watch: !on });
        qc.invalidateQueries({ queryKey: qk.libraries });
      }}
      className="flex h-7 shrink-0 items-center gap-2 rounded-md px-2 text-caption text-secondary hover:bg-hover"
    >
      <span className={cn("relative h-4 w-7 rounded-full transition-colors", on ? "bg-accent" : "bg-active")}>
        <span
          className={cn(
            "absolute top-0.5 size-3 rounded-full bg-white transition-[left]",
            on ? "left-3.5" : "left-0.5",
          )}
        />
      </span>
      自动监听
    </button>
  );
}

/** 媒体库为空时的演示影片：让每种卡片样式都有真实观感的预览 */
const DEMO_CARD_MOVIE: MovieCardData & { overview?: string } = {
  id: 0,
  title: "星河旅人",
  originalTitle: "The Star Wanderer",
  year: 2024,
  runtimeMin: 128,
  rating: 8.6,
  poster: {
    src: `${import.meta.env.BASE_URL}card-demo-poster.webp`,
    color: "#1b2a33",
    width: 800,
    height: 1200,
  },
  resolution: 2160,
  resolutionLabel: "4K",
  hdr: "HDR",
  genres: ["科幻", "冒险"],
  played: false,
  favorite: true,
  progress: 0.35,
  offline: false,
  fileCount: 1,
  overview: "一位孤独的旅人穿过被月光照亮的山谷，寻找传说中坠落在湖心的星辰。",
};

/** 卡片样式：用真实影片预览每个内置模板，点击即切换（模板定义见 packages/card-engine/src/builtin.ts） */
function CardStyleSection() {
  const current = useUi((s) => s.cardTemplate);
  const setTemplate = useUi((s) => s.setCardTemplate);
  const home = useHome();
  const sample =
    home.data?.sections.flatMap((x) => x.items).find((m) => m.poster && m.rating) ?? home.data?.spotlight;
  const preview = sample
    ? { ...toMovieCardData(sample, 160), overview: sample.overview ?? undefined }
    : DEMO_CARD_MOVIE;
  return (
    <Section title="卡片样式">
      <div className="flex flex-col gap-4 px-5 py-4">
        <div className="text-caption text-tertiary">
          海报墙上卡片的样子。每种样式都是一份声明式模板，以后也可以由插件提供。
        </div>
        <div className="grid grid-cols-5 gap-3">
          {builtinTemplates.map((t) => {
            const active = t.id === current;
            return (
              <button
                key={t.id}
                type="button"
                onClick={() => setTemplate(t.id)}
                className={cn(
                  "flex flex-col gap-2 rounded-lg p-2 text-left transition-colors",
                  active ? "bg-accent-soft ring-1 ring-accent/50" : "hover:bg-hover",
                )}
              >
                <div className="pointer-events-none">
                  <TemplateCard template={t} movie={preview} sizes="140px" tabIndex={-1} />
                </div>
                <div className="flex items-center gap-1.5 text-body font-medium">
                  {active && <Check className="size-3.5 text-accent" strokeWidth={3} />}
                  {t.name}
                </div>
                <div className="text-micro text-tertiary">{t.description}</div>
              </button>
            );
          })}
        </div>
      </div>
    </Section>
  );
}

function VideoInfoSection() {
  const qc = useQueryClient();
  const q = useQuery({
    queryKey: ["settings", "ffprobe"],
    queryFn: () => rpc<{ configured: string | null; found: string | null }>("settings.ffprobe.get"),
  });
  const [path, setPath] = useState<string | null>(null);
  const value = path ?? q.data?.configured ?? "";
  const save = async () => {
    try {
      await rpc("settings.ffprobe.set", { path: value.trim() || null });
      qc.invalidateQueries({ queryKey: ["settings", "ffprobe"] });
      toast("已保存，正在读取视频信息");
    } catch (e) {
      toast.error((e as Error).message);
    }
  };
  return (
    <Section title="视频信息">
      <div className="flex flex-col gap-3 px-5 py-4">
        <div className="flex items-center gap-2 text-body">
          <span className={cn("size-2 shrink-0 rounded-full", q.data?.found ? "bg-success" : "bg-warning")} />
          {q.data?.found ? (
            <span className="min-w-0">
              已找到 ffprobe：
              <span className="selectable font-mono text-caption break-all text-secondary">
                {q.data.found}
              </span>
            </span>
          ) : (
            <span>未找到 ffprobe，时长、编码、音轨等信息只能从 NFO 读取</span>
          )}
        </div>
        <div className="text-caption text-tertiary">
          用 ffprobe 读取视频的实际时长、分辨率、编码、HDR、音轨与字幕轨。默认在 C:\ffmpeg、用户目录下的
          ffmpeg 与系统 PATH 中查找，也可以手动指定。
        </div>
        <div className="flex gap-2">
          <Input
            className="flex-1"
            value={value}
            onChange={(e) => setPath(e.target.value)}
            placeholder="留空自动查找，例如 C:\ffmpeg\bin\ffprobe.exe"
          />
          <Button onClick={save}>保存</Button>
        </div>
      </div>
    </Section>
  );
}
