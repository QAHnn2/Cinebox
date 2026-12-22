import { cva, type VariantProps } from "class-variance-authority";
import { X } from "lucide-react";
import type { HTMLAttributes, ReactNode } from "react";
import { cn } from "../lib/cn";

const chipVariants = cva(
  "inline-flex h-7 items-center gap-1.5 rounded-full px-3 text-caption font-medium whitespace-nowrap transition-colors duration-(--motion-fast)",
  {
    variants: {
      tone: {
        neutral: "bg-active text-primary",
        accent: "bg-accent-soft text-accent",
        outline: "border border-border-strong text-secondary",
      },
      interactive: { true: "cursor-pointer hover:brightness-125", false: "" },
    },
    defaultVariants: { tone: "neutral", interactive: false },
  },
);

export interface ChipProps extends HTMLAttributes<HTMLSpanElement>, VariantProps<typeof chipVariants> {
  icon?: ReactNode;
  /** 传入时显示移除按钮 */
  onRemove?: () => void;
  color?: string;
}

/** 胶囊：已生效的筛选条件、标签、类型 */
export function Chip({
  className,
  tone,
  interactive,
  icon,
  onRemove,
  color,
  children,
  style,
  ...props
}: ChipProps) {
  return (
    <span
      className={cn(chipVariants({ tone, interactive }), onRemove && "pr-1.5", className)}
      style={color ? { ...style, color, background: `color-mix(in srgb, ${color} 16%, transparent)` } : style}
      {...props}
    >
      {icon && <span className="flex [&_svg]:size-3.5">{icon}</span>}
      {children}
      {onRemove && (
        <button
          type="button"
          aria-label="移除"
          onClick={onRemove}
          className="ml-0.5 flex size-4 items-center justify-center rounded-full opacity-70 hover:bg-white/15 hover:opacity-100"
        >
          <X className="size-3" />
        </button>
      )}
    </span>
  );
}
