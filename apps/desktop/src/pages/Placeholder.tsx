import { Button } from "@cinebox/ui";
import { Link } from "@tanstack/react-router";
import type { ReactNode } from "react";

/** 尚未实现的页面：保持与正式页面一致的页头，内容区显示空状态 */
export function Placeholder({
  title,
  icon,
  children,
}: {
  title: string;
  icon: ReactNode;
  children: ReactNode;
}) {
  return (
    <div className="flex min-h-full flex-col">
      <div className="flex h-16 shrink-0 items-center gap-3 px-8">
        <h1 className="text-title-lg">{title}</h1>
      </div>
      <div className="flex flex-1 flex-col items-center justify-center gap-4 pb-16 text-center">
        <div className="flex size-14 items-center justify-center rounded-full bg-raised text-tertiary [&_svg]:size-6">
          {icon}
        </div>
        <p className="max-w-sm text-body text-secondary">{children}</p>
        <Link to="/">
          <Button variant="outline">添加文件夹</Button>
        </Link>
      </div>
    </div>
  );
}
