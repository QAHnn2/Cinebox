import type { ReactNode } from "react";
import { cn } from "../lib/cn";
import { CardCheck, CardCorner, CardFooter, CardFrame, CardRoot, type CardRootProps } from "./primitives";
import type { CardAspect } from "./types";

/*
 * 插槽式卡片。所有卡片预设（海报卡、横幅卡、人物卡、系列卡）以及
 * 声明式卡片模板最终都渲染成它：选积木、放进插槽即可得到一种新卡片。
 *
 *   ┌ topLeft ───────── topRight ┐
 *   │          media             │
 *   │          hover             │   ← 悬停遮罩层
 *   ├ bottomLeft ─── bottomRight ┤
 *   └────────── bottom ──────────┘   ← 贴底（进度条）
 *     footer                         ← 图片下方文字区
 */

export interface MediaCardSlots {
  media: ReactNode;
  topLeft?: ReactNode;
  topRight?: ReactNode;
  bottomLeft?: ReactNode;
  bottomRight?: ReactNode;
  bottom?: ReactNode;
  hover?: ReactNode;
  /** 叠在图片内部底部的文字（横幅卡用） */
  caption?: ReactNode;
  footer?: ReactNode;
}

export interface MediaCardProps extends MediaCardSlots, Omit<CardRootProps, "children"> {
  aspect?: CardAspect;
  round?: boolean;
  lift?: boolean;
  /** 多选模式：显示勾选框 */
  selectable?: boolean;
  onToggleSelect?: () => void;
  footerAlign?: "start" | "center";
}

export function MediaCard({
  aspect = "poster",
  round,
  lift = true,
  media,
  topLeft,
  topRight,
  bottomLeft,
  bottomRight,
  bottom,
  hover,
  caption,
  footer,
  selected,
  selectable,
  onToggleSelect,
  footerAlign = "start",
  className,
  ...rootProps
}: MediaCardProps) {
  return (
    <CardRoot selected={selected} className={className} {...rootProps}>
      <CardFrame aspect={aspect} round={round} lift={lift}>
        {media}
        {caption && (
          <div className="pointer-events-none absolute inset-x-0 bottom-0 z-10 bg-[linear-gradient(0deg,rgb(0_0_0/0.8),transparent)] px-3 pt-10 pb-3 text-on-media">
            {caption}
          </div>
        )}
        {topLeft && !selected && <CardCorner corner="top-left">{topLeft}</CardCorner>}
        {topRight && <CardCorner corner="top-right">{topRight}</CardCorner>}
        {bottomLeft && <CardCorner corner="bottom-left">{bottomLeft}</CardCorner>}
        {bottomRight && <CardCorner corner="bottom-right">{bottomRight}</CardCorner>}
        {hover}
        {bottom}
        {(selectable || selected) && <CardCheck checked={!!selected} onToggle={onToggleSelect} />}
      </CardFrame>
      {footer && (
        <CardFooter className={cn(footerAlign === "center" && "items-center text-center")}>
          {footer}
        </CardFooter>
      )}
    </CardRoot>
  );
}
