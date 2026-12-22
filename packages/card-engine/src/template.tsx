import {
  CardAction,
  type CardActionId,
  type CardAspect,
  CardBadge,
  CardFallback,
  CardMedia,
  CardMeta,
  CardOverlay,
  CardPlayedMark,
  CardProgress,
  CardRating,
  CardTitle,
  Chip,
  cn,
  formatRuntime,
  MediaCard,
  type MediaCardProps,
  type MovieCardData,
} from "@cinebox/ui";
import { Check, Heart, MoreHorizontal, Play } from "lucide-react";
import { memo, type ReactNode } from "react";
import { compile, references } from "./expr.ts";

/*
 * 声明式卡片模板（docs/03-技术选型与架构.md §5.3）。
 * 一份 JSON 描述卡片的比例、图片来源，以及每个插槽里放哪些积木、绑定哪个字段、什么条件下显示。
 * 引擎把它编译成组件：条件表达式预编译，渲染开销与手写组件相同。
 */

export type BlockType =
  "badge" | "rating" | "progress" | "played" | "favorite" | "title" | "meta" | "genres" | "text";

export interface Block {
  type: BlockType;
  /** 绑定的字段，如 "rating"；可带格式化器："runtimeMin|duration" */
  bind?: string | string[];
  /** 固定文字（badge 用） */
  text?: string;
  /** 显示条件，如 "resolution >= 2160 && !offline" */
  when?: string;
  tone?: "dark" | "light" | "accent" | "danger";
  /** rating：star / number；text：muted / strong */
  style?: string;
  lines?: 1 | 2;
  max?: number;
}

export interface OverlaySpec {
  /** 居中的大按钮 */
  primary?: "play" | null;
  /** 右下角的小按钮 */
  actions?: ("favorite" | "played" | "more")[];
  /** 遮罩上显示的文字块（如简介） */
  blocks?: Block[];
}

export interface CardTemplate {
  id: string;
  name: string;
  description?: string;
  entity: "movie";
  aspect: CardAspect;
  /** 悬停上浮，默认开启 */
  lift?: boolean;
  media: { bind: "poster" | "backdrop"; fallback?: "generated" | "none" };
  slots: {
    topLeft?: Block[];
    topRight?: Block[];
    bottomLeft?: Block[];
    bottomRight?: Block[];
    bottom?: Block[];
    caption?: Block[];
    hover?: OverlaySpec;
    footer?: Block[];
  };
}

/** 模板可以绑定的字段：卡片数据 + 几个派生字段 */
export const BINDABLE_FIELDS = [
  "title",
  "originalTitle",
  "year",
  "runtimeMin",
  "rating",
  "userRating",
  "resolution",
  "resolutionLabel",
  "hdr",
  "hdrLabel",
  "genres",
  "genre",
  "played",
  "favorite",
  "progress",
  "offline",
  "fileCount",
  "overview",
] as const;

type Scope = MovieCardData & { hdrLabel?: string; genre?: string; overview?: string };

const FORMATTERS: Record<string, (v: unknown) => ReactNode> = {
  duration: (v) => (typeof v === "number" && v > 0 ? formatRuntime(v) : undefined),
  fixed1: (v) => (typeof v === "number" ? v.toFixed(1) : undefined),
  minutes: (v) => (typeof v === "number" ? `${v} 分钟` : undefined),
  upper: (v) => (typeof v === "string" ? v.toUpperCase() : undefined),
};

function read(scope: Scope, expr: string): ReactNode {
  const [field, fmt] = expr.split("|").map((x) => x.trim()) as [string, string | undefined];
  const v = (scope as unknown as Record<string, unknown>)[field];
  if (fmt) return FORMATTERS[fmt]?.(v);
  if (v == null || v === false) return undefined;
  if (Array.isArray(v)) return v.join(" / ");
  return v as ReactNode;
}

// ───────────────────────── 校验 ─────────────────────────

export interface ValidationResult {
  ok: boolean;
  errors: string[];
}

const BLOCK_TYPES: BlockType[] = [
  "badge",
  "rating",
  "progress",
  "played",
  "favorite",
  "title",
  "meta",
  "genres",
  "text",
];

/** 校验模板（插件或用户提供的 JSON），返回中文错误列表 */
export function validateTemplate(t: unknown): ValidationResult {
  const errors: string[] = [];
  const x = t as Partial<CardTemplate>;
  if (!x || typeof x !== "object") return { ok: false, errors: ["模板不是对象"] };
  if (!x.id || typeof x.id !== "string") errors.push("缺少 id");
  if (!x.name) errors.push("缺少 name");
  if (x.entity !== "movie") errors.push("entity 目前只支持 movie");
  if (!["poster", "backdrop", "square"].includes(x.aspect as string))
    errors.push("aspect 应为 poster / backdrop / square");
  if (!x.media || !["poster", "backdrop"].includes(x.media.bind))
    errors.push("media.bind 应为 poster 或 backdrop");
  const fields = new Set<string>(BINDABLE_FIELDS);
  const checkBlocks = (where: string, blocks?: Block[]) => {
    for (const [i, b] of (blocks ?? []).entries()) {
      const at = `${where}[${i}]`;
      if (!BLOCK_TYPES.includes(b.type)) errors.push(`${at}：未知的积木类型 ${b.type}`);
      for (const bind of ([] as string[]).concat(b.bind ?? [])) {
        const [f, fmt] = bind.split("|").map((s) => s.trim());
        if (f && !fields.has(f)) errors.push(`${at}：不能绑定字段 ${f}`);
        if (fmt && !FORMATTERS[fmt]) errors.push(`${at}：未知的格式化器 ${fmt}`);
      }
      if (b.when) {
        try {
          compile(b.when);
          for (const r of references(b.when))
            if (!fields.has(r)) errors.push(`${at}：条件里引用了未知字段 ${r}`);
        } catch (e) {
          errors.push(`${at}：${(e as Error).message}`);
        }
      }
    }
  };
  for (const k of [
    "topLeft",
    "topRight",
    "bottomLeft",
    "bottomRight",
    "bottom",
    "caption",
    "footer",
  ] as const) {
    checkBlocks(`slots.${k}`, x.slots?.[k]);
  }
  checkBlocks("slots.hover.blocks", x.slots?.hover?.blocks);
  return { ok: errors.length === 0, errors };
}

/** 标题下方文字区的高度（px），海报墙据此计算行高 */
export function footerHeight(t: CardTemplate): number {
  const blocks = t.slots.footer ?? [];
  if (!blocks.length) return 0;
  const h = blocks.reduce((sum, b) => {
    if (b.type === "title") return sum + (b.lines === 2 ? 44 : 22);
    if (b.type === "genres") return sum + 26;
    return sum + 18;
  }, 0);
  return h + 10 + (blocks.length - 1) * 2;
}

// ───────────────────────── 渲染 ─────────────────────────

export interface TemplateCardProps extends Omit<MediaCardProps, "media" | "aspect"> {
  template: CardTemplate;
  movie: MovieCardData & { overview?: string };
  onAction?: (action: CardActionId, movie: MovieCardData) => void;
  sizes?: string;
}

function renderBlock(b: Block, s: Scope, key: number, onAction?: (a: CardActionId) => void): ReactNode {
  if (b.when && !compile(b.when)(s as unknown as Record<string, unknown>)) return null;
  const binds = ([] as string[]).concat(b.bind ?? []);
  const first = binds[0];
  switch (b.type) {
    case "badge": {
      const text = b.text ?? (first ? read(s, first) : undefined);
      return text ? (
        <CardBadge key={key} tone={b.tone}>
          {text}
        </CardBadge>
      ) : null;
    }
    case "rating": {
      const v = (s as unknown as Record<string, unknown>)[first ?? "rating"];
      return typeof v === "number" ? (
        <CardRating key={key} value={v} style={b.style === "number" ? "number" : "star"} />
      ) : null;
    }
    case "progress":
      return <CardProgress key={key} value={s.progress} />;
    case "played":
      return s.played ? <CardPlayedMark key={key} /> : null;
    case "favorite":
      return s.favorite ? (
        <span
          key={key}
          className="flex size-5 items-center justify-center rounded-full bg-black/60 text-accent"
        >
          <Heart className="size-3 fill-current" />
        </span>
      ) : null;
    case "title":
      return (
        <CardTitle key={key} lines={b.lines ?? 1}>
          {read(s, first ?? "title")}
        </CardTitle>
      );
    case "meta":
      return <CardMeta key={key} items={binds.map((x) => read(s, x))} />;
    case "genres":
      return s.genres.length ? (
        <div key={key} className="flex gap-1 overflow-hidden pt-1">
          {s.genres.slice(0, b.max ?? 2).map((g) => (
            <Chip key={g} tone="outline" className="h-5 px-2 text-micro">
              {g}
            </Chip>
          ))}
        </div>
      ) : null;
    case "text": {
      const v = first ? read(s, first) : b.text;
      if (!v) return null;
      return (
        <div
          key={key}
          className={cn(
            "min-w-0",
            b.style === "strong" ? "text-title text-white drop-shadow" : "text-caption text-white/75",
            b.lines === 2 ? "line-clamp-2" : b.lines === 1 ? "truncate" : "line-clamp-4",
          )}
        >
          {v}
        </div>
      );
    }
  }
  void onAction;
  return null;
}

function blocks(list: Block[] | undefined, s: Scope): ReactNode | undefined {
  if (!list?.length) return undefined;
  const nodes = list.map((b, i) => renderBlock(b, s, i)).filter(Boolean);
  return nodes.length ? nodes : undefined;
}

/** 用模板渲染一张影片卡片 */
export const TemplateCard = memo(function TemplateCard({
  template: t,
  movie: m,
  onAction,
  sizes,
  ...rest
}: TemplateCardProps) {
  const s: Scope = {
    ...m,
    hdrLabel: m.hdr ? (m.hdr === "DV" ? "杜比视界" : "HDR") : undefined,
    genre: m.genres[0],
  };
  const image = t.media.bind === "backdrop" ? (m.backdrop ?? m.poster) : m.poster;
  const hover = t.slots.hover;
  const caption = blocks(t.slots.caption, s);
  const footer = blocks(t.slots.footer, s);
  return (
    <MediaCard
      aspect={t.aspect}
      lift={t.lift ?? true}
      offline={m.offline}
      media={
        <CardMedia
          image={image}
          alt={m.title}
          sizes={sizes}
          fallback={
            t.media.fallback === "none" ? undefined : (
              <CardFallback title={m.title} subtitle={m.year?.toString()} />
            )
          }
        />
      }
      topLeft={blocks(t.slots.topLeft, s)}
      topRight={blocks(t.slots.topRight, s)}
      bottomLeft={blocks(t.slots.bottomLeft, s)}
      bottomRight={blocks(t.slots.bottomRight, s)}
      bottom={blocks(t.slots.bottom, s)}
      caption={caption ? <div className="flex flex-col gap-0.5">{caption}</div> : undefined}
      hover={
        hover ? (
          <CardOverlay>
            {hover.blocks?.length ? (
              <div className="absolute inset-x-0 top-0 flex flex-col gap-1 p-3">
                {blocks(hover.blocks, s)}
              </div>
            ) : null}
            {hover.primary === "play" && (
              <CardAction primary label="播放" icon={<Play />} onAction={() => onAction?.("play", m)} />
            )}
            {!!hover.actions?.length && (
              <div className="absolute right-2 bottom-2 flex gap-1.5">
                {hover.actions.includes("played") && (
                  <CardAction
                    label={m.played ? "标记为未看" : "标记为看过"}
                    icon={<Check />}
                    active={m.played}
                    onAction={() => onAction?.("played", m)}
                  />
                )}
                {hover.actions.includes("favorite") && (
                  <CardAction
                    label={m.favorite ? "取消收藏" : "收藏"}
                    icon={<Heart />}
                    active={m.favorite}
                    onAction={() => onAction?.("favorite", m)}
                  />
                )}
                {hover.actions.includes("more") && (
                  <CardAction label="更多" icon={<MoreHorizontal />} onAction={() => onAction?.("more", m)} />
                )}
              </div>
            )}
          </CardOverlay>
        ) : undefined
      }
      footer={footer}
      {...rest}
    />
  );
});
