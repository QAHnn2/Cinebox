import { Check, Star } from "lucide-react";
import {
  type CSSProperties,
  type HTMLAttributes,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
  type Ref,
  useState,
} from "react";
import { cn } from "../lib/cn";
import { blurhashToDataUrl } from "./blurhash";
import { aspectRatio, type CardAspect, type CardImage } from "./types";

/*
 * 卡片积木。每个积木只做一件事，由 MediaCard 的插槽或声明式模板组合。
 * 设计规范见 docs/02-交互与视觉设计.md §4.1；组合方式见 docs/03-技术选型与架构.md §5。
 */

// ───────────────────────── CardRoot ─────────────────────────

export interface CardRootProps extends HTMLAttributes<HTMLDivElement> {
  selected?: boolean;
  offline?: boolean;
  onOpen?: () => void;
  ref?: Ref<HTMLDivElement>;
}

export function CardRoot({
  selected,
  offline,
  onOpen,
  className,
  children,
  onClick,
  onKeyDown,
  ...props
}: CardRootProps) {
  return (
    // 卡片内含按钮，不能用 <button> 包裹，因此用 div + role="button"；多选状态用 aria-pressed 表达
    <div
      role="button"
      tabIndex={0}
      aria-pressed={selected || undefined}
      data-offline={offline || undefined}
      data-selected={selected || undefined}
      className={cn("group/card relative flex flex-col gap-2.5 outline-none", className)}
      onClick={(e: MouseEvent<HTMLDivElement>) => {
        onClick?.(e);
        if (!e.defaultPrevented) onOpen?.();
      }}
      onKeyDown={(e: KeyboardEvent<HTMLDivElement>) => {
        onKeyDown?.(e);
        if (!e.defaultPrevented && e.key === "Enter" && e.target === e.currentTarget) onOpen?.();
      }}
      {...props}
    >
      {children}
    </div>
  );
}

// ───────────────────────── CardFrame（图片区容器） ─────────────────────────

export interface CardFrameProps extends HTMLAttributes<HTMLDivElement> {
  aspect?: CardAspect;
  round?: boolean;
  lift?: boolean;
}

/** 固定比例的图片区外框：承载悬停上浮、焦点环、选中描边，所有角标都定位在它内部 */
export function CardFrame({
  aspect = "poster",
  round,
  lift = true,
  className,
  style,
  children,
  ...props
}: CardFrameProps) {
  return (
    <div
      className={cn(
        "@container relative isolate overflow-hidden bg-raised",
        round ? "rounded-full" : "rounded-md",
        "transition-[transform,box-shadow] duration-(--motion-base) ease-standard",
        "shadow-[0_0_0_1px_var(--border-subtle)]",
        lift && "group-hover/card:-translate-y-1 group-hover/card:shadow-card-hover",
        "group-focus-visible/card:shadow-[0_0_0_2px_var(--bg-base),0_0_0_4px_var(--accent)]",
        "group-data-[selected]/card:shadow-[0_0_0_2px_var(--bg-base),0_0_0_4px_var(--accent)]",
        className,
      )}
      style={{ aspectRatio: aspectRatio[aspect], ...style }}
      {...props}
    >
      {children}
    </div>
  );
}

// ───────────────────────── CardMedia ─────────────────────────

export interface CardMediaProps {
  image?: CardImage;
  alt?: string;
  /** 无图或加载失败时显示 */
  fallback?: ReactNode;
  /** 卡片在布局中的实际宽度，用于 sizes 选档 */
  sizes?: string;
  className?: string;
  /** 悬停时轻微放大 */
  zoom?: boolean;
}

/** 图片区：BlurHash 占位 → 清晰图渐显；失败回退；离线去色 */
export function CardMedia({ image, alt = "", fallback, sizes, className, zoom = true }: CardMediaProps) {
  const [loaded, setLoaded] = useState(false);
  const [failed, setFailed] = useState(false);
  const [lastSrc, setLastSrc] = useState(image?.src);
  if (image?.src !== lastSrc) {
    setLastSrc(image?.src);
    setLoaded(false);
    setFailed(false);
  }

  if (!image || failed) return <>{fallback}</>;

  const placeholder = image.blurhash ? blurhashToDataUrl(image.blurhash) : undefined;
  const bg: CSSProperties = {
    backgroundColor: image.color,
    backgroundImage: placeholder ? `url(${placeholder})` : undefined,
    backgroundSize: "cover",
  };

  return (
    <div className={cn("absolute inset-0", className)} style={bg}>
      <img
        src={image.src}
        srcSet={image.srcSet}
        sizes={sizes}
        alt={alt}
        draggable={false}
        loading="lazy"
        decoding="async"
        onLoad={() => setLoaded(true)}
        onError={() => setFailed(true)}
        className={cn(
          "size-full object-cover transition-[opacity,transform,filter] duration-(--motion-slow) ease-standard",
          loaded ? "opacity-100" : "opacity-0",
          zoom && "group-hover/card:scale-[1.04]",
          "group-data-[offline]/card:grayscale-[0.6] group-data-[offline]/card:brightness-75",
        )}
      />
    </div>
  );
}

// ───────────────────────── CardFallback ─────────────────────────

function hashString(s: string) {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619);
  return h >>> 0;
}

export interface CardFallbackProps {
  title: string;
  subtitle?: string;
  /** 圆形头像场景：显示首字母 */
  variant?: "poster" | "initials";
  className?: string;
}

/** 无图时的生成式封面：根据标题算出稳定的渐变色，排版片名，而不是灰色占位 */
export function CardFallback({ title, subtitle, variant = "poster", className }: CardFallbackProps) {
  const h = hashString(title);
  const hue1 = h % 360;
  const hue2 = (hue1 + 40 + ((h >> 9) % 80)) % 360;
  const style: CSSProperties = {
    background: `linear-gradient(155deg, oklch(0.42 0.09 ${hue1}) 0%, oklch(0.22 0.06 ${hue2}) 100%)`,
  };
  if (variant === "initials") {
    const initials = [...title.replace(/\s+/g, "")].slice(0, title.match(/[一-鿿]/) ? 1 : 2).join("");
    return (
      <div className={cn("absolute inset-0 flex items-center justify-center", className)} style={style}>
        <span className="text-title-lg text-white/85 uppercase">{initials}</span>
      </div>
    );
  }
  return (
    <div
      className={cn("absolute inset-0 flex flex-col justify-end p-[9%] text-white", className)}
      style={style}
    >
      <div
        className="absolute inset-0 opacity-[0.07] mix-blend-overlay"
        style={{ backgroundImage: "repeating-linear-gradient(0deg, #fff 0 1px, transparent 1px 3px)" }}
      />
      <span className="relative line-clamp-4 text-[clamp(14px,11cqw,26px)] leading-[1.15] font-bold tracking-tight text-balance">
        {title}
      </span>
      {subtitle && <span className="relative mt-1.5 text-caption text-white/60">{subtitle}</span>}
    </div>
  );
}

// ───────────────────────── 角标 / 评分 / 进度 ─────────────────────────

type Corner = "top-left" | "top-right" | "bottom-left" | "bottom-right";
const cornerCls: Record<Corner, string> = {
  "top-left": "top-2 left-2",
  "top-right": "top-2 right-2",
  "bottom-left": "bottom-2 left-2",
  "bottom-right": "bottom-2 right-2",
};

/** 角落定位容器，插槽内容都放在这里 */
export function CardCorner({
  corner,
  className,
  children,
}: {
  corner: Corner;
  className?: string;
  children: ReactNode;
}) {
  return (
    <div
      className={cn(
        "pointer-events-none absolute z-10 flex gap-1",
        corner.endsWith("right") && "flex-row-reverse",
        cornerCls[corner],
        className,
      )}
    >
      {children}
    </div>
  );
}

export interface CardBadgeProps {
  children: ReactNode;
  tone?: "dark" | "accent" | "danger" | "light";
  className?: string;
}

/** 画质、HDR、离线等角标 */
export function CardBadge({ children, tone = "dark", className }: CardBadgeProps) {
  return (
    <span
      className={cn(
        "inline-flex h-[18px] items-center rounded-sm px-1.5 text-micro tracking-wide uppercase",
        tone === "dark" && "bg-black/65 text-white backdrop-blur-sm",
        tone === "light" && "bg-white/90 text-black",
        tone === "accent" && "bg-accent text-accent-contrast",
        tone === "danger" && "bg-danger text-white",
        className,
      )}
    >
      {children}
    </span>
  );
}

export interface CardRatingProps {
  value?: number;
  /** star：★ 8.7（默认）；number：只有数字 */
  style?: "star" | "number";
  className?: string;
}

export function CardRating({ value, style = "star", className }: CardRatingProps) {
  if (value == null) return null;
  return (
    <span
      className={cn(
        "tabular inline-flex h-[18px] items-center gap-0.5 rounded-sm bg-black/65 px-1.5 text-micro font-semibold text-white backdrop-blur-sm",
        className,
      )}
    >
      {style === "star" && <Star className="size-2.5 fill-rating text-rating" />}
      {value.toFixed(1)}
    </span>
  );
}

export function CardProgress({ value, className }: { value?: number; className?: string }) {
  if (!value || value <= 0) return null;
  return (
    <div className={cn("absolute inset-x-0 bottom-0 z-10 h-[3px] bg-black/50", className)}>
      <div className="h-full bg-accent" style={{ width: `${Math.min(1, value) * 100}%` }} />
    </div>
  );
}

/** 已看过的小对勾 */
export function CardPlayedMark({ className }: { className?: string }) {
  return (
    <span
      title="已看过"
      className={cn(
        "flex size-5 items-center justify-center rounded-full bg-accent text-accent-contrast shadow-[0_1px_4px_rgb(0_0_0/0.4)]",
        className,
      )}
    >
      <Check className="size-3" strokeWidth={3} />
    </span>
  );
}

// ───────────────────────── 悬停遮罩与动作 ─────────────────────────

export function CardOverlay({ children, className }: { children?: ReactNode; className?: string }) {
  return (
    <div
      className={cn(
        "absolute inset-0 z-20 flex items-center justify-center opacity-0",
        "bg-[linear-gradient(180deg,rgb(0_0_0/0.15)_0%,rgb(0_0_0/0.35)_50%,rgb(0_0_0/0.75)_100%)]",
        "transition-opacity duration-(--motion-base) ease-standard",
        "group-hover/card:opacity-100 group-focus-within/card:opacity-100",
        className,
      )}
    >
      {children}
    </div>
  );
}

export interface CardActionProps {
  label: string;
  icon: ReactNode;
  onAction?: () => void;
  /** 主动作（播放）显示为大圆按钮，居中 */
  primary?: boolean;
  active?: boolean;
  className?: string;
}

export function CardAction({ label, icon, onAction, primary, active, className }: CardActionProps) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      tabIndex={-1}
      onClick={(e) => {
        e.preventDefault();
        e.stopPropagation();
        onAction?.();
      }}
      className={cn(
        "flex items-center justify-center rounded-full text-white transition-[transform,background-color] duration-(--motion-fast) ease-standard",
        "hover:scale-110 active:scale-95",
        primary
          ? "size-12 bg-white/95 text-black shadow-[0_4px_16px_rgb(0_0_0/0.4)] [&_svg]:size-5 [&_svg]:fill-current"
          : "size-8 bg-black/55 backdrop-blur-md hover:bg-black/75 [&_svg]:size-4",
        active && !primary && "text-accent [&_svg]:fill-current",
        className,
      )}
    >
      {icon}
    </button>
  );
}

// ───────────────────────── 选择 ─────────────────────────

export function CardCheck({ checked, onToggle }: { checked: boolean; onToggle?: () => void }) {
  return (
    <button
      type="button"
      role="checkbox"
      aria-checked={checked}
      aria-label="选择"
      tabIndex={-1}
      onClick={(e) => {
        e.preventDefault();
        e.stopPropagation();
        onToggle?.();
      }}
      className={cn(
        "absolute top-2 left-2 z-30 flex size-5 items-center justify-center rounded-full border-2 transition-all duration-(--motion-fast)",
        checked
          ? "border-accent bg-accent text-accent-contrast"
          : "border-white/80 bg-black/30 text-transparent opacity-0 group-hover/card:opacity-100",
      )}
    >
      <Check className="size-3" strokeWidth={3} />
    </button>
  );
}

// ───────────────────────── 文字区 ─────────────────────────

export function CardFooter({ className, children }: { className?: string; children: ReactNode }) {
  return <div className={cn("flex min-w-0 flex-col gap-0.5 px-0.5", className)}>{children}</div>;
}

export function CardTitle({
  children,
  lines = 1,
  className,
}: {
  children: ReactNode;
  lines?: 1 | 2;
  className?: string;
}) {
  return (
    <div
      className={cn(
        "text-body font-medium text-primary transition-colors group-hover/card:text-accent",
        lines === 1 ? "truncate" : "line-clamp-2",
        className,
      )}
      title={typeof children === "string" ? children : undefined}
    >
      {children}
    </div>
  );
}

/** 副信息行：传入数组，自动过滤空值并用 · 连接 */
export function CardMeta({ items, className }: { items: ReactNode[]; className?: string }) {
  const visible = items.filter((x) => x !== undefined && x !== null && x !== false && x !== "");
  if (visible.length === 0) return null;
  return (
    <div
      className={cn(
        "tabular flex min-w-0 items-center gap-1.5 truncate text-caption text-secondary",
        className,
      )}
    >
      {visible.map((x, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: 顺序固定
        <span key={i} className="flex items-center gap-1.5">
          {i > 0 && <span className="text-tertiary">·</span>}
          {x}
        </span>
      ))}
    </div>
  );
}

// ───────────────────────── 叠放（系列卡） ─────────────────────────

export function CardStack({ images, alt }: { images: CardImage[]; alt?: string }) {
  const shown = images.slice(0, 3);
  return (
    <div className="collection-stack absolute inset-0" data-count={shown.length}>
      <div className="collection-stack-inner">
        {shown.map((img, i) => (
          <div key={img.src} data-slot={i} className="collection-stack-card">
            <img
              src={img.src}
              alt={i === 0 ? alt : ""}
              className="size-full object-cover"
              loading="lazy"
              decoding="async"
              draggable={false}
            />
            <span className="collection-stack-spine" aria-hidden />
            <span className="collection-stack-sheen" aria-hidden />
          </div>
        ))}
      </div>
    </div>
  );
}
