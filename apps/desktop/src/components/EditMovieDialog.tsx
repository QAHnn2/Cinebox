import { Button, Chip, cn, Dialog, Input, toast } from "@cinebox/ui";
import { useQueryClient } from "@tanstack/react-query";
import { Lock, Plus } from "lucide-react";
import { type ReactNode, useState } from "react";
import { rpc } from "../api/client";
import { qk, useFacets } from "../api/hooks";
import type { MovieDetail, MoviePatch } from "../api/types";

/*
 * 影片编辑。保存后被修改的字段进入"锁定"状态，重新扫描不会覆盖（字段旁显示锁）。
 * 标识名是将来刮削时使用的标准名称，默认是主视频文件名，用来应对文件名不规范的情况。
 */

interface Draft {
  scrapeName: string;
  title: string;
  originalTitle: string;
  sortTitle: string;
  year: string;
  releaseDate: string;
  runtime: string;
  contentRating: string;
  tagline: string;
  overview: string;
  genres: string[];
  tags: string[];
}

function toDraft(d: MovieDetail): Draft {
  return {
    scrapeName: d.scrapeName ?? "",
    title: d.card.title,
    originalTitle: d.card.originalTitle ?? "",
    sortTitle: d.sortTitle ?? "",
    year: d.card.year?.toString() ?? "",
    releaseDate: d.releaseDate ?? "",
    runtime: d.card.runtimeMin?.toString() ?? "",
    contentRating: d.contentRating ?? "",
    tagline: d.tagline ?? "",
    overview: d.overview ?? "",
    genres: d.card.genres,
    tags: d.tags,
  };
}

/** 只提交改动过的字段 */
function diff(a: Draft, b: Draft): MoviePatch {
  const p: MoviePatch = {};
  const num = (s: string) => (s.trim() ? Number(s) : null);
  if (a.scrapeName !== b.scrapeName) p.scrapeName = b.scrapeName;
  if (a.title !== b.title) p.title = b.title;
  if (a.originalTitle !== b.originalTitle) p.originalTitle = b.originalTitle;
  if (a.sortTitle !== b.sortTitle) p.sortTitle = b.sortTitle;
  if (a.year !== b.year) p.year = num(b.year);
  if (a.releaseDate !== b.releaseDate) p.releaseDate = b.releaseDate;
  if (a.runtime !== b.runtime) p.runtime = num(b.runtime);
  if (a.contentRating !== b.contentRating) p.contentRating = b.contentRating;
  if (a.tagline !== b.tagline) p.tagline = b.tagline;
  if (a.overview !== b.overview) p.overview = b.overview;
  if (a.genres.join("|") !== b.genres.join("|")) p.genres = b.genres;
  if (a.tags.join("|") !== b.tags.join("|")) p.tags = b.tags;
  return p;
}

export function EditMovieDialog({ detail, onClose }: { detail: MovieDetail; onClose: () => void }) {
  const qc = useQueryClient();
  const [initial] = useState(() => toDraft(detail));
  const [d, setD] = useState(initial);
  const [busy, setBusy] = useState(false);
  const facets = useFacets();
  const locked = new Set(detail.lockedFields);
  const set = <K extends keyof Draft>(k: K, v: Draft[K]) => setD((x) => ({ ...x, [k]: v }));
  const patch = diff(initial, d);
  const changed = Object.keys(patch).length > 0;
  const fileName = detail.files[0]?.path
    .split(/[\\/]/)
    .pop()
    ?.replace(/\.[^.]+$/, "");

  const yearInvalid = d.year.trim() !== "" && !/^\d{4}$/.test(d.year.trim());
  const runtimeInvalid = d.runtime.trim() !== "" && !/^\d{1,4}$/.test(d.runtime.trim());

  const save = async () => {
    if (!d.title.trim()) return toast.error("标题不能为空");
    if (!d.scrapeName.trim()) return toast.error("标识名不能为空");
    setBusy(true);
    try {
      await rpc("movies.update", { id: detail.card.id, patch });
      qc.invalidateQueries({ queryKey: ["movies"] });
      qc.invalidateQueries({ queryKey: qk.home });
      toast("已保存", { description: "修改过的字段已锁定，重新扫描不会覆盖。" });
      onClose();
    } catch (e) {
      toast.error((e as Error).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      title="编辑影片信息"
      description={detail.folderPath ?? undefined}
      width={720}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            取消
          </Button>
          <Button
            variant="primary"
            disabled={!changed || busy || yearInvalid || runtimeInvalid}
            onClick={save}
          >
            {busy ? "正在保存…" : "保存"}
          </Button>
        </>
      }
    >
      <div className="grid max-h-[62vh] grid-cols-2 gap-x-5 gap-y-4 pb-1">
        <Field
          label="标识名"
          locked={locked.has("scrapeName")}
          hint={`刮削时用来查找影片的标准名称，建议写成"片名 年份"。默认是视频文件名${fileName ? `：${fileName}` : ""}`}
          className="col-span-2"
        >
          <Input
            value={d.scrapeName}
            onChange={(e) => set("scrapeName", e.target.value)}
            placeholder="例如：Metropolis 1927"
          />
        </Field>
        <Field label="标题" locked={locked.has("title")}>
          <Input value={d.title} onChange={(e) => set("title", e.target.value)} invalid={!d.title.trim()} />
        </Field>
        <Field label="原名" locked={locked.has("originalTitle")}>
          <Input value={d.originalTitle} onChange={(e) => set("originalTitle", e.target.value)} />
        </Field>
        <Field label="年份" locked={locked.has("year")}>
          <Input
            value={d.year}
            onChange={(e) => set("year", e.target.value)}
            placeholder="1927"
            invalid={yearInvalid}
          />
        </Field>
        <Field label="上映日期" locked={locked.has("releaseDate")}>
          <Input
            value={d.releaseDate}
            onChange={(e) => set("releaseDate", e.target.value)}
            placeholder="1927-01-10"
          />
        </Field>
        <Field label="时长（分钟）" locked={locked.has("runtime")}>
          <Input
            value={d.runtime}
            onChange={(e) => set("runtime", e.target.value)}
            invalid={runtimeInvalid}
          />
        </Field>
        <Field label="分级" locked={locked.has("contentRating")}>
          <Input
            value={d.contentRating}
            onChange={(e) => set("contentRating", e.target.value)}
            placeholder="PG-13"
          />
        </Field>
        <Field
          label="排序标题"
          locked={locked.has("sortTitle")}
          hint="留空则按标题拼音排序"
          className="col-span-2"
        >
          <Input value={d.sortTitle} onChange={(e) => set("sortTitle", e.target.value)} />
        </Field>
        <Field label="类型" locked={locked.has("genres")} className="col-span-2">
          <TokenInput
            values={d.genres}
            onChange={(v) => set("genres", v)}
            suggestions={facets.data?.genres.map((g) => g.label) ?? []}
            placeholder="输入类型后回车"
          />
        </Field>
        <Field label="标签" locked={locked.has("tags")} className="col-span-2">
          <TokenInput
            values={d.tags}
            onChange={(v) => set("tags", v)}
            suggestions={facets.data?.tags.map((g) => g.label) ?? []}
            placeholder="输入标签后回车"
          />
        </Field>
        <Field label="标语" locked={locked.has("tagline")} className="col-span-2">
          <Input value={d.tagline} onChange={(e) => set("tagline", e.target.value)} />
        </Field>
        <Field label="简介" locked={locked.has("overview")} className="col-span-2">
          <textarea
            value={d.overview}
            onChange={(e) => set("overview", e.target.value)}
            rows={5}
            className="w-full resize-y rounded-md border border-border-subtle bg-sunken px-2.5 py-2 text-body leading-6 text-primary outline-none focus:border-accent focus:shadow-[0_0_0_3px_var(--accent-soft)]"
          />
        </Field>
      </div>
    </Dialog>
  );
}

function Field({
  label,
  hint,
  locked,
  className,
  children,
}: {
  label: string;
  hint?: string;
  locked?: boolean;
  className?: string;
  children: ReactNode;
}) {
  return (
    <div className={cn("flex flex-col gap-1.5", className)}>
      <span className="flex items-center gap-1.5 text-caption text-secondary">
        {label}
        {locked && (
          <span title="已手动编辑，扫描不会覆盖" className="flex text-tertiary">
            <Lock className="size-3" />
          </span>
        )}
      </span>
      {children}
      {hint && <span className="text-micro text-tertiary">{hint}</span>}
    </div>
  );
}

/** 多值输入：回车添加，点 × 删除，下方给出已有值作为快捷选项 */
function TokenInput({
  values,
  onChange,
  suggestions,
  placeholder,
}: {
  values: string[];
  onChange: (v: string[]) => void;
  suggestions: string[];
  placeholder?: string;
}) {
  const [text, setText] = useState("");
  const add = (v: string) => {
    const t = v.trim();
    if (t && !values.includes(t)) onChange([...values, t]);
    setText("");
  };
  const rest = suggestions.filter((s) => !values.includes(s) && (!text || s.includes(text))).slice(0, 12);
  return (
    <div className="flex flex-col gap-2">
      <div className="flex min-h-8 flex-wrap items-center gap-1.5 rounded-md border border-border-subtle bg-sunken px-1.5 py-1 focus-within:border-accent">
        {values.map((v) => (
          <Chip key={v} onRemove={() => onChange(values.filter((x) => x !== v))}>
            {v}
          </Chip>
        ))}
        <input
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" || e.key === "," || e.key === "，") {
              e.preventDefault();
              add(text);
            } else if (e.key === "Backspace" && !text && values.length) {
              onChange(values.slice(0, -1));
            }
          }}
          onBlur={() => text && add(text)}
          placeholder={values.length ? "" : placeholder}
          className="h-6 min-w-24 flex-1 bg-transparent px-1 text-body outline-none placeholder:text-tertiary"
        />
      </div>
      {rest.length > 0 && (
        <div className="flex flex-wrap gap-1">
          {rest.map((s) => (
            <button
              key={s}
              type="button"
              onClick={() => add(s)}
              className="inline-flex h-6 items-center gap-1 rounded-full border border-border-subtle px-2 text-micro text-secondary hover:border-border-strong hover:text-primary"
            >
              <Plus className="size-3" />
              {s}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
