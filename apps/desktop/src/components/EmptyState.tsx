import { Button } from "@cinebox/ui";
import type { ReactNode } from "react";

export function EmptyState({
  icon,
  title,
  description,
  action,
  children,
}: {
  icon: ReactNode;
  title: string;
  description?: string;
  action?: { label: string; onClick: () => void };
  children?: ReactNode;
}) {
  return (
    <div className="flex flex-col items-center justify-center gap-3 px-8 py-24 text-center">
      <div className="mb-1 flex size-14 items-center justify-center rounded-full bg-raised text-tertiary [&_svg]:size-6">
        {icon}
      </div>
      <div className="text-title">{title}</div>
      {description && <p className="max-w-sm text-body text-secondary">{description}</p>}
      {action && (
        <Button variant="outline" className="mt-2" onClick={action.onClick}>
          {action.label}
        </Button>
      )}
      {children && <div className="mt-2">{children}</div>}
    </div>
  );
}
