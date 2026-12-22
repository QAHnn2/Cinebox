import type { HTMLAttributes } from "react";
import { cn } from "../lib/cn";

export function Spinner({ className, ...props }: HTMLAttributes<HTMLSpanElement>) {
  return (
    <span
      role="status"
      aria-label="加载中"
      className={cn(
        "inline-block size-4 animate-spin rounded-full border-2 border-current border-r-transparent opacity-70",
        className,
      )}
      {...props}
    />
  );
}

export function Skeleton({ className, ...props }: HTMLAttributes<HTMLDivElement>) {
  return (
    <div
      className={cn(
        "rounded-md bg-[linear-gradient(90deg,var(--bg-raised)_25%,var(--bg-overlay)_50%,var(--bg-raised)_75%)] bg-[length:200%_100%] animate-[cbx-skeleton_1.6s_ease-in-out_infinite]",
        className,
      )}
      {...props}
    />
  );
}

export function ProgressBar({
  value,
  className,
  ...props
}: HTMLAttributes<HTMLDivElement> & { value: number }) {
  const pct = Math.max(0, Math.min(1, value)) * 100;
  return (
    <div
      role="progressbar"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(pct)}
      className={cn("h-1 w-full overflow-hidden rounded-full bg-active", className)}
      {...props}
    >
      <div
        className="h-full rounded-full bg-accent transition-[width] duration-(--motion-base)"
        style={{ width: `${pct}%` }}
      />
    </div>
  );
}

export function Separator({ className, ...props }: HTMLAttributes<HTMLDivElement>) {
  return <div role="separator" className={cn("h-px bg-border-subtle", className)} {...props} />;
}
