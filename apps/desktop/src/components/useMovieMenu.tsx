import { Button, ConfirmDialog, Dialog, Input, type MenuEntry, toast } from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import {
  Box,
  Camera,
  Download,
  Eraser,
  Eye,
  EyeOff,
  FolderOpen,
  Heart,
  HeartOff,
  Info,
  ListPlus,
  Pencil,
  PencilLine,
  Play,
  Plus,
  Trash2,
  TriangleAlert,
} from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";
import { useMovieActions } from "../api/actions";
import { rpc } from "../api/client";
import { useManualCollections, useMovieDetail } from "../api/hooks";
import type { MovieCard } from "../api/types";
import { withUndo } from "../api/undo";
import { useSelection } from "../stores/selection";
import { DeepRenameDialog } from "./DeepRenameDialog";
import { Dvd3dDialog } from "./Dvd3dDialog";
import { NewListDialog } from "./BatchBar";
import { ScrapeDialog } from "./ScrapeDialog";
import { ScreenshotPosterDialog } from "./ScreenshotPosterDialog";

/*
 * 影片右键菜单。海报墙、列表、横幅、首页共用，菜单打开的对话框也由这里管理。
 * 右键点在已多选的影片上时，刮削、看过、收藏作用于全部所选影片。
 */
export function useMovieMenu(movie: MovieCard | undefined | null, selectable = false) {
  const actions = useMovieActions();
  const qc = useQueryClient();
  const lists = useManualCollections();
  const [dialog, setDialog] = useState<null | "newList" | "scrape" | "scrapeBatch" | "shot" | "rename" | "deepRename" | "remove" | "deletePermanent" | "clearMeta" | "clearMetaBatch" | "dvd3d">(null);
  const [batchIds, setBatchIds] = useState<number[]>([]);

  const items = (): MenuEntry[] => {
    if (!movie) return [];
    const m = movie;
    // 右键点在多选范围内：批量操作所选影片
    const sel = useSelection.getState().ids;
    const multi = selectable && sel.size > 1 && sel.has(m.id) ? [...sel] : null;
    const addToList = (id: number) => {
      const l = lists.data?.find((x) => x.id === id);
      const ids = multi ?? [m.id];
      withUndo(
        qc,
        `已将${multi ? ` ${ids.length} 部影片` : `《${m.title}》`}加入“${l?.name ?? "片单"}”`,
        () => rpc("collections.addItems", { id, ids }),
      );
    };
    const batch = (method: string, extra: Record<string, unknown>, msg: string) =>
      rpc(method, { ids: multi, ...extra })
        .then(() => {
          qc.invalidateQueries();
          toast(`${msg}（${multi?.length} 部）`);
        })
        .catch((e) => toast.error((e as Error).message));
    if (multi) {
      return [
        { id: "lbl", type: "label", label: `已选 ${multi.length} 部` },
        {
          id: "scrapeSel",
          label: `刮削所选 ${multi.length} 部…`,
          icon: <Download />,
          onSelect: () => {
            setBatchIds(multi);
            setDialog("scrapeBatch");
          },
        },
        {
          id: "clearMetaBatch",
          label: `清理所选 ${multi.length} 部的元数据…`,
          icon: <Eraser />,
          onSelect: () => {
            setBatchIds(multi);
            setDialog("clearMetaBatch");
          },
        },
        { id: "s0", type: "separator" },
        {
          id: "played",
          label: "全部标记为看过",
          icon: <Eye />,
          onSelect: () => batch("movies.setPlayed", { played: true }, "已标记为看过"),
        },
        {
          id: "unplayed",
          label: "全部标记为未看",
          icon: <EyeOff />,
          onSelect: () => batch("movies.setPlayed", { played: false }, "已标记为未看"),
        },
        {
          id: "fav",
          label: "全部收藏",
          icon: <Heart />,
          onSelect: () => batch("movies.setFavorite", { favorite: true }, "已收藏"),
        },
        {
          id: "list",
          type: "submenu",
          label: "加入片单",
          icon: <ListPlus />,
          items: [
            ...(lists.data ?? []).map(
              (l): MenuEntry => ({ id: `l${l.id}`, label: l.name, onSelect: () => addToList(l.id) }),
            ),
            ...(lists.data?.length ? [{ id: "s", type: "separator" as const }] : []),
            {
              id: "new",
              label: "新建片单…",
              icon: <Plus />,
              onSelect: () => {
                setBatchIds(multi);
                setDialog("newList");
              },
            },
          ],
        },
      ];
    }
    return [
      {
        id: "play",
        label: "播放",
        icon: <Play />,
        shortcut: "Ctrl Enter",
        onSelect: () => actions.play(m),
        disabled: m.offline,
      },
      {
        id: "open",
        label: "查看详情",
        icon: <Info />,
        shortcut: "Enter",
        onSelect: () => actions.open(m.id),
      },
      ...(m.dvdCover
        ? [
            {
              id: "dvd3d",
              label: "查看 3D 艺术",
              icon: <Box />,
              onSelect: () => setDialog("dvd3d"),
            } satisfies MenuEntry,
          ]
        : []),
      { id: "s1", type: "separator" },
      m.played
        ? {
            id: "unplayed",
            label: "标记为未看",
            icon: <EyeOff />,
            shortcut: "W",
            onSelect: () => actions.setPlayed([m], false),
          }
        : {
            id: "played",
            label: "标记为看过",
            icon: <Eye />,
            shortcut: "W",
            onSelect: () => actions.setPlayed([m], true),
          },
      m.favorite
        ? {
            id: "unfav",
            label: "取消收藏",
            icon: <HeartOff />,
            shortcut: "F",
            onSelect: () => actions.setFavorite([m], false),
          }
        : {
            id: "fav",
            label: "收藏",
            icon: <Heart />,
            shortcut: "F",
            onSelect: () => actions.setFavorite([m], true),
          },
      {
        id: "list",
        type: "submenu",
        label: "加入片单",
        icon: <ListPlus />,
        items: [
          ...(lists.data ?? []).map(
            (l): MenuEntry => ({ id: `l${l.id}`, label: l.name, onSelect: () => addToList(l.id) }),
          ),
          ...(lists.data?.length ? [{ id: "s", type: "separator" as const }] : []),
          {
            id: "new",
            label: "新建片单…",
            icon: <Plus />,
            onSelect: () => {
              setBatchIds([m.id]);
              setDialog("newList");
            },
          },
        ],
      },
      { id: "s2", type: "separator" },
      { id: "scrape", label: "刮削…", icon: <Download />, onSelect: () => setDialog("scrape") },
      {
        id: "clearMeta",
        label: "清理元数据…",
        icon: <Eraser />,
        onSelect: () => setDialog("clearMeta"),
      },
      {
        id: "shot",
        label: "用截图生成海报…",
        icon: <Camera />,
        disabled: m.offline,
        onSelect: () => setDialog("shot"),
      },
      { id: "s3", type: "separator" },
      {
        id: "rename",
        label: "重命名…",
        icon: <Pencil />,
        onSelect: () => setDialog("rename"),
      },
      {
        id: "deepRename",
        label: "深度重命名…",
        icon: <PencilLine />,
        disabled: m.offline,
        onSelect: () => setDialog("deepRename"),
      },
      {
        id: "folder",
        label: "打开所在文件夹",
        icon: <FolderOpen />,
        onSelect: () => actions.revealFolder(m.id),
      },
      { id: "s4", type: "separator" },
      {
        id: "remove",
        label: "移除此电影",
        icon: <Trash2 />,
        danger: true,
        onSelect: () => setDialog("remove"),
      },
      { id: "s5", type: "separator" },
      {
        id: "deletePermanent",
        label: "彻底删除此电影…",
        icon: <TriangleAlert className="text-danger" />,
        danger: true,
        onSelect: () => setDialog("deletePermanent"),
      },
    ];
  };

  const close = () => setDialog(null);
  let dialogs: ReactNode = null;
  if (movie && dialog === "dvd3d" && movie.dvdCover)
    dialogs = <Dvd3dDialog movie={movie} onClose={close} />;
  else if (movie && dialog === "scrape")
    dialogs = <ScrapeDialog mode="single" itemId={movie.id} title={movie.title} onClose={close} />;
  else if (dialog === "scrapeBatch") dialogs = <ScrapeDialog mode="batch" ids={batchIds} onClose={close} />;
  else if (dialog === "newList") dialogs = <NewListDialog ids={batchIds} onClose={close} />;
  else if (movie && dialog === "shot")
    dialogs = (
      <ScreenshotPosterDialog itemId={movie.id} title={movie.title} year={movie.year} onClose={close} />
    );
  else if (movie && dialog === "rename")
    dialogs = <RenameMovieDialog id={movie.id} title={movie.title} onClose={close} />;
  else if (movie && dialog === "deepRename")
    dialogs = <DeepRenameDialog id={movie.id} title={movie.title} onClose={close} />;
  else if (dialog === "clearMeta" || dialog === "clearMetaBatch") {
    const ids = dialog === "clearMetaBatch" ? batchIds : movie ? [movie.id] : [];
    const n = ids.length;
    const what = n <= 1 && movie ? `《${movie.title}》` : `所选 ${n} 部影片`;
    dialogs = (
      <ConfirmDialog
        open
        onOpenChange={(o) => !o && close()}
        title={`清理${what}的元数据？`}
        description="将清空刮削得到的简介、演职员、类型、标签、年份、外部评分、别名以及海报/背景等图片；标题恢复为刮削名（默认取自文件名）。不会删除视频文件，也不会影响观看记录、收藏、片单和你的评分。可使用 Ctrl+Z 撤销。"
        confirmLabel="清理元数据"
        danger
        onConfirm={() => {
          if (n > 0) withUndo(qc, `已清理${what}的元数据`, () => rpc("movies.clearMetadata", { ids }));
          close();
        }}
      />
    );
  } else if (movie && dialog === "remove")
    dialogs = (
      <ConfirmDialog
        open
        onOpenChange={(o) => !o && close()}
        title={`移除《${movie.title}》？`}
        description="只会从 Cinebox 中移除这条记录，不会删除硬盘上的视频文件；之后重新扫描也会保持忽略。可以使用 Ctrl+Z 撤销。"
        confirmLabel="移除"
        danger
        onConfirm={() => {
          withUndo(qc, `已移除《${movie.title}》`, () => rpc("movies.remove", { ids: [movie.id] }));
          close();
        }}
      />
    );
  else if (movie && dialog === "deletePermanent")
    dialogs = <PermanentDeleteDialog movie={movie} onClose={close} />;

  return { items, dialogs };
}

/** 彻底删除：高风险、不可撤销，必须勾选确认后才能执行 */
function PermanentDeleteDialog({ movie, onClose }: { movie: MovieCard; onClose: () => void }) {
  const qc = useQueryClient();
  const [ack, setAck] = useState(false);
  const [busy, setBusy] = useState(false);
  const confirm = async () => {
    if (!ack || busy) return;
    setBusy(true);
    try {
      const r = await rpc<{ filesDeleted: number; filesMissing: number; imagesDeleted: number; thumbsDeleted: number }>(
        "movies.deletePermanently",
        { id: movie.id },
      );
      qc.invalidateQueries();
      toast(
        r.filesDeleted > 0
          ? `已彻底删除《${movie.title}》（删除 ${r.filesDeleted} 个视频文件）`
          : `已彻底删除《${movie.title}》的元数据（视频文件此前已不存在）`,
      );
      onClose();
    } catch (e) {
      toast.error((e as Error).message);
      setBusy(false);
    }
  };
  return (
    <Dialog
      open
      onOpenChange={(o) => {
        if (!o && !busy) onClose();
      }}
      width={480}
      title={`彻底删除《${movie.title}》？`}
      description={<span className="font-medium text-danger">高危操作 · 不可恢复</span>}
      footer={
        <>
          <Button variant="ghost" disabled={busy} onClick={onClose}>
            取消
          </Button>
          <Button
            variant="danger"
            className="bg-danger text-white hover:brightness-110"
            disabled={!ack || busy}
            onClick={confirm}
          >
            {busy ? "正在彻底删除…" : "永久删除"}
          </Button>
        </>
      }
    >
      <div className="space-y-3 text-body text-secondary">
        <div className="flex items-start gap-2 rounded-md border border-danger/30 bg-danger-soft p-3">
          <TriangleAlert className="mt-0.5 size-4 shrink-0 text-danger" />
          <div className="text-caption leading-relaxed">
            <p className="font-semibold text-danger">会将电影文件和元数据一起彻底删除</p>
            <p className="mt-1">
              硬盘上的视频文件与 Cinebox 中的记录会同时被永久移除，无法恢复。
            </p>
          </div>
        </div>
        <ul className="list-disc space-y-1 pl-5 text-caption">
          <li>硬盘上的该影片视频文件（含多个版本 / 分段）</li>
          <li>电影记录、演职员关联、类型标签、观看记录、收藏、片单关联、精彩瞬间</li>
          <li>已托管的封面、背景、DVD 封面等图片和缩略图缓存</li>
        </ul>
        {movie.offline && (
          <p className="text-caption text-warning">
            当前影片为离线状态：如果所在磁盘不可访问，删除会被拒绝，不会改动任何数据。
          </p>
        )}
        <p className="text-caption font-medium text-danger">此操作无法撤销，Ctrl+Z 也无法恢复。</p>
        <label className="flex cursor-pointer items-start gap-2 rounded-md border border-border-subtle p-3 text-body text-primary">
          <input
            type="checkbox"
            checked={ack}
            disabled={busy}
            onChange={(e) => setAck(e.target.checked)}
            className="mt-0.5"
          />
          <span>我已知晓风险，确认永久删除该电影的视频文件和元数据</span>
        </label>
      </div>
    </Dialog>
  );
}

/** 重命名：只修改刮削时用来匹配影片的名称，不修改硬盘上的文件名 */
function RenameMovieDialog({ id, title, onClose }: { id: number; title: string; onClose: () => void }) {
  const qc = useQueryClient();
  const { data } = useMovieDetail(id);
  const [name, setName] = useState("");
  const [ready, setReady] = useState(false);
  useEffect(() => {
    if (!ready && data) {
      setName(data.detail.scrapeName ?? data.detail.card.title ?? title);
      setReady(true);
    }
  }, [data, ready, title]);
  const save = async () => {
    const v = name.trim();
    if (!v) {
      toast.error("名称不能为空");
      return;
    }
    await withUndo(qc, `已重命名《${title}》`, () =>
      rpc("movies.update", { id, patch: { scrapeName: v } }),
    );
    onClose();
  };
  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      title="重命名（刮削名）"
      description="只修改刮削时用来匹配影片的名称，不会重命名硬盘上的文件。"
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            取消
          </Button>
          <Button variant="primary" disabled={!name.trim()} onClick={save}>
            保存
          </Button>
        </>
      }
    >
      <Input
        autoFocus
        value={name}
        onChange={(e) => setName(e.target.value)}
        onKeyDown={(e) => e.key === "Enter" && name.trim() && save()}
        placeholder="例如：Metropolis 1927"
      />
    </Dialog>
  );
}
