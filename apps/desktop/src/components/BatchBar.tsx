import { Button, Dialog, DropdownMenu, IconButton, type MenuEntry, toast } from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import {
  Download,
  Eye,
  EyeOff,
  FolderMinus,
  Heart,
  HeartOff,
  ListPlus,
  Plus,
  Shapes,
  Tags,
  X,
} from "lucide-react";
import { useEffect, useState } from "react";
import { rpc } from "../api/client";
import { useFacets, useManualCollections, useTags } from "../api/hooks";
import { withUndo } from "../api/undo";
import { useSelection } from "../stores/selection";
import { ScrapeDialog } from "./ScrapeDialog";

/*
 * 多选后底部出现的批量操作栏：看过 / 收藏 / 标签 / 类型 / 片单。
 * 每个操作都可以撤销（Toast 上的按钮或 Ctrl+Z）。
 */
export function BatchBar({ collectionId }: { collectionId?: number }) {
  const { ids, clear } = useSelection();
  const qc = useQueryClient();
  const [scraping, setScraping] = useState(false);
  const [dialog, setDialog] = useState<null | "addTags" | "removeTags" | "addGenres" | "newList">(null);
  const lists = useManualCollections();
  const list = [...ids];
  const n = list.length;

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && !dialog && clear();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [clear, dialog]);

  if (n === 0) return null;

  const simple = (method: string, args: Record<string, unknown>, msg: string) =>
    rpc(method, { ids: list, ...args })
      .then(() => {
        qc.invalidateQueries();
        toast(msg);
      })
      .catch((e) => toast.error((e as Error).message));

  const listMenu: MenuEntry[] = [
    { id: "lbl", type: "label", label: "加入片单" },
    ...(lists.data ?? []).map(
      (l): MenuEntry => ({
        id: `l${l.id}`,
        label: `${l.name}（${l.itemCount}）`,
        onSelect: () =>
          withUndo(qc, `已加入“${l.name}”`, () => rpc("collections.addItems", { id: l.id, ids: list })),
      }),
    ),
    { id: "s", type: "separator" },
    { id: "new", label: "新建片单…", icon: <Plus />, onSelect: () => setDialog("newList") },
  ];

  return (
    <>
      <div className="fixed bottom-6 left-1/2 z-40 flex -translate-x-1/2 items-center gap-1 rounded-xl border border-border-strong bg-overlay px-2 py-1.5 shadow-overlay animate-[cbx-pop-in_var(--motion-base)_var(--ease-standard)]">
        <span className="tabular px-2 text-body font-medium">已选 {n} 部</span>
        <span className="mx-1 h-5 w-px bg-border-subtle" />
        <Button size="sm" variant="ghost" icon={<Download />} onClick={() => setScraping(true)}>
          刮削
        </Button>
        <Button
          size="sm"
          variant="ghost"
          icon={<Eye />}
          onClick={() => simple("movies.setPlayed", { played: true }, `已将 ${n} 部标记为看过`)}
        >
          看过
        </Button>
        <Button
          size="sm"
          variant="ghost"
          icon={<EyeOff />}
          onClick={() => simple("movies.setPlayed", { played: false }, `已将 ${n} 部标记为未看`)}
        >
          未看
        </Button>
        <DropdownMenu
          side="top"
          trigger={
            <Button size="sm" variant="ghost" icon={<Heart />}>
              收藏
            </Button>
          }
          items={[
            {
              id: "fav",
              label: "加入收藏",
              icon: <Heart />,
              onSelect: () => simple("movies.setFavorite", { favorite: true }, `已收藏 ${n} 部`),
            },
            {
              id: "unfav",
              label: "取消收藏",
              icon: <HeartOff />,
              onSelect: () => simple("movies.setFavorite", { favorite: false }, `已取消收藏 ${n} 部`),
            },
          ]}
        />
        <DropdownMenu
          side="top"
          trigger={
            <Button size="sm" variant="ghost" icon={<Tags />}>
              标签
            </Button>
          }
          items={[
            { id: "add", label: "添加标签…", icon: <Plus />, onSelect: () => setDialog("addTags") },
            { id: "rm", label: "移除标签…", icon: <X />, onSelect: () => setDialog("removeTags") },
          ]}
        />
        <Button size="sm" variant="ghost" icon={<Shapes />} onClick={() => setDialog("addGenres")}>
          类型
        </Button>
        <DropdownMenu
          side="top"
          trigger={
            <Button size="sm" variant="ghost" icon={<ListPlus />}>
              片单
            </Button>
          }
          items={listMenu}
        />
        {collectionId != null && (
          <Button
            size="sm"
            variant="ghost"
            icon={<FolderMinus />}
            onClick={() =>
              withUndo(qc, `已从片单移出 ${n} 部`, () =>
                rpc("collections.removeItems", { id: collectionId, ids: list }),
              ).then(clear)
            }
          >
            移出片单
          </Button>
        )}
        <span className="mx-1 h-5 w-px bg-border-subtle" />
        <IconButton label="取消选择（Esc）" size="sm" onClick={clear}>
          <X />
        </IconButton>
      </div>
      {dialog && dialog !== "newList" && (
        <ValuesDialog mode={dialog} ids={list} onClose={() => setDialog(null)} />
      )}
      {dialog === "newList" && <NewListDialog ids={list} onClose={() => setDialog(null)} />}
      {scraping && <ScrapeDialog mode="batch" ids={list} onClose={() => setScraping(false)} />}
    </>
  );
}

function ValuesDialog({
  mode,
  ids,
  onClose,
}: {
  mode: "addTags" | "removeTags" | "addGenres";
  ids: number[];
  onClose: () => void;
}) {
  const qc = useQueryClient();
  const tags = useTags();
  const facets = useFacets();
  const [text, setText] = useState("");
  const [values, setValues] = useState<string[]>([]);
  const suggestions =
    mode === "addGenres"
      ? (facets.data?.genres.map((g) => g.label) ?? [])
      : (tags.data?.map((t) => t.name) ?? []);
  const title = { addTags: "添加标签", removeTags: "移除标签", addGenres: "添加类型" }[mode];
  const add = (v: string) => {
    const t = v.trim();
    if (t && !values.includes(t)) setValues([...values, t]);
    setText("");
  };
  const submit = async () => {
    const all = text.trim() ? [...values, text.trim()] : values;
    if (!all.length) return;
    await withUndo(qc, `${title}：${all.join("、")}（${ids.length} 部）`, () =>
      rpc("movies.batch", { ids, op: mode, values: all }),
    );
    onClose();
  };
  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      title={`${title}（${ids.length} 部）`}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            取消
          </Button>
          <Button variant="primary" disabled={!values.length && !text.trim()} onClick={submit}>
            确定
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <div className="flex min-h-9 flex-wrap items-center gap-1.5 rounded-md border border-border-subtle bg-sunken px-2 py-1 focus-within:border-accent">
          {values.map((v) => (
            <span
              key={v}
              className="inline-flex h-6 items-center gap-1 rounded-full bg-active px-2.5 text-caption"
            >
              {v}
              <button
                type="button"
                aria-label="移除"
                onClick={() => setValues(values.filter((x) => x !== v))}
                className="opacity-60 hover:opacity-100"
              >
                <X className="size-3" />
              </button>
            </span>
          ))}
          <input
            autoFocus
            value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                text.trim() ? add(text) : submit();
              }
            }}
            placeholder="输入后回车，可添加多个"
            className="h-7 min-w-32 flex-1 bg-transparent px-1 text-body outline-none placeholder:text-tertiary"
          />
        </div>
        {suggestions.length > 0 && (
          <div className="flex max-h-32 flex-wrap gap-1 overflow-y-auto">
            {suggestions
              .filter((s) => !values.includes(s) && (!text || s.includes(text)))
              .slice(0, 30)
              .map((s) => (
                <button
                  key={s}
                  type="button"
                  onClick={() => add(s)}
                  className="inline-flex h-6 items-center rounded-full border border-border-subtle px-2.5 text-caption text-secondary hover:border-border-strong hover:text-primary"
                >
                  {s}
                </button>
              ))}
          </div>
        )}
      </div>
    </Dialog>
  );
}

export function NewListDialog({ ids, onClose }: { ids: number[]; onClose: () => void }) {
  const qc = useQueryClient();
  const [name, setName] = useState("");
  const submit = async () => {
    try {
      await rpc("collections.create", { name, items: ids });
      qc.invalidateQueries();
      toast(`已创建片单“${name.trim()}”${ids.length ? `，加入 ${ids.length} 部` : ""}`);
      onClose();
    } catch (e) {
      toast.error((e as Error).message);
    }
  };
  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      title="新建片单"
      description="片单是自己整理的影片清单，例如“周末片单”“想和家人一起看”。"
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            取消
          </Button>
          <Button variant="primary" disabled={!name.trim()} onClick={submit}>
            创建
          </Button>
        </>
      }
    >
      <input
        autoFocus
        value={name}
        onChange={(e) => setName(e.target.value)}
        onKeyDown={(e) => e.key === "Enter" && name.trim() && submit()}
        placeholder="片单名称"
        className="h-9 w-full rounded-md border border-border-subtle bg-sunken px-3 text-body outline-none focus:border-accent"
      />
    </Dialog>
  );
}
