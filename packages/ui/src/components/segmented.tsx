import type { ReactNode } from "react";
import { cn } from "../lib/cn";

export interface SegmentedOption<T extends string> {
  value: T;
  label: string;
  icon?: ReactNode;
}

export interface SegmentedProps<T extends string> {
  value: T;
  onValueChange: (v: T) => void;
  options: SegmentedOption<T>[];
  /** 只显示图标，label 用作提示与无障碍名称 */
  iconOnly?: boolean;
  className?: string;
}

/** 分段切换：视图模式（海报墙 / 列表 / 横幅）、主题等 */
export function Segmented<T extends string>({
  value,
  onValueChange,
  options,
  iconOnly,
  className,
}: SegmentedProps<T>) {
  return (
    <div
      role="radiogroup"
      className={cn("inline-flex h-8 items-center gap-0.5 rounded-md bg-sunken p-0.5", className)}
    >
      {options.map((o) => {
        const active = o.value === value;
        return (
          <button
            key={o.value}
            type="button"
            role="radio"
            aria-checked={active}
            aria-label={o.label}
            title={iconOnly ? o.label : undefined}
            onClick={() => onValueChange(o.value)}
            className={cn(
              "inline-flex h-7 items-center justify-center gap-1.5 rounded-[6px] text-caption font-medium transition-colors duration-(--motion-fast) [&_svg]:size-4",
              iconOnly ? "w-7" : "px-2.5",
              active
                ? "bg-active text-primary shadow-[0_1px_2px_rgb(0_0_0/0.2)]"
                : "text-tertiary hover:text-primary",
            )}
          >
            {o.icon}
            {!iconOnly && o.label}
          </button>
        );
      })}
    </div>
  );
}
