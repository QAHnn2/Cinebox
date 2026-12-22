import type { HTMLAttributes } from "react";
import { cn } from "../lib/cn";

/** 快捷键提示。传入 "Ctrl K" 会拆成两个键帽。 */
export function Kbd({ className, children, ...props }: HTMLAttributes<HTMLElement>) {
  const keys = typeof children === "string" ? children.split(/\s+/) : [children];
  return (
    <span className={cn("inline-flex items-center gap-0.5", className)} {...props}>
      {keys.map((k, i) => (
        <kbd
          // biome-ignore lint/suspicious/noArrayIndexKey: 键序固定
          key={i}
          className="inline-flex h-[18px] min-w-[18px] items-center justify-center rounded-sm border border-border-subtle bg-raised px-1 font-sans text-micro text-tertiary"
        >
          {k}
        </kbd>
      ))}
    </span>
  );
}
