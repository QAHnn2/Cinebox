import * as CM from "@radix-ui/react-context-menu";
import * as DM from "@radix-ui/react-dropdown-menu";
import { Check, ChevronRight } from "lucide-react";
import type { ComponentProps, ReactNode } from "react";
import { cn } from "../lib/cn";
import { Kbd } from "./kbd";

/*
 * 下拉菜单与右键菜单共用一套样式。
 * 菜单内容由数据描述（MenuEntry[]），便于插件追加菜单项。
 */

export type MenuEntry =
  | {
      type?: "item";
      id: string;
      label: string;
      icon?: ReactNode;
      shortcut?: string;
      danger?: boolean;
      disabled?: boolean;
      onSelect?: () => void;
    }
  | { type: "checkbox"; id: string; label: string; checked: boolean; onCheckedChange: (v: boolean) => void }
  | { type: "separator"; id: string }
  | { type: "label"; id: string; label: string }
  | { type: "submenu"; id: string; label: string; icon?: ReactNode; items: MenuEntry[] };

const contentCls =
  "z-50 min-w-[200px] overflow-hidden rounded-lg border border-border-subtle bg-overlay p-1 text-body shadow-overlay animate-[cbx-pop-in_var(--motion-base)_var(--ease-standard)]";
const itemCls = cn(
  "relative flex h-8 cursor-default select-none items-center gap-2.5 rounded-md px-2 text-primary outline-none",
  "data-[highlighted]:bg-hover data-[disabled]:opacity-40 [&_svg]:size-4 [&_svg]:text-secondary",
);

type Parts = typeof DM | typeof CM;

function renderEntries(P: Parts, entries: MenuEntry[]): ReactNode {
  return entries.map((e) => {
    switch (e.type) {
      case "separator":
        return <P.Separator key={e.id} className="mx-1 my-1 h-px bg-border-subtle" />;
      case "label":
        return (
          <P.Label key={e.id} className="px-2 pt-1.5 pb-1 text-caption text-tertiary">
            {e.label}
          </P.Label>
        );
      case "checkbox":
        return (
          <P.CheckboxItem
            key={e.id}
            className={itemCls}
            checked={e.checked}
            onCheckedChange={e.onCheckedChange}
            onSelect={(ev) => ev.preventDefault()}
          >
            <span className="flex size-4 items-center justify-center">
              <P.ItemIndicator>
                <Check className="!text-accent" />
              </P.ItemIndicator>
            </span>
            {e.label}
          </P.CheckboxItem>
        );
      case "submenu":
        return (
          <P.Sub key={e.id}>
            <P.SubTrigger className={cn(itemCls, "data-[state=open]:bg-hover")}>
              {e.icon}
              <span className="flex-1">{e.label}</span>
              <ChevronRight className="size-3.5" />
            </P.SubTrigger>
            <P.Portal>
              <P.SubContent className={contentCls} sideOffset={4}>
                {renderEntries(P, e.items)}
              </P.SubContent>
            </P.Portal>
          </P.Sub>
        );
      default:
        return (
          <P.Item
            key={e.id}
            className={cn(
              itemCls,
              e.danger && "text-danger [&_svg]:text-danger data-[highlighted]:bg-danger-soft",
            )}
            disabled={e.disabled}
            onSelect={e.onSelect}
          >
            {e.icon}
            <span className="flex-1 truncate">{e.label}</span>
            {e.shortcut && <Kbd>{e.shortcut}</Kbd>}
          </P.Item>
        );
    }
  });
}

export interface DropdownMenuProps {
  trigger: ReactNode;
  items: MenuEntry[];
  align?: ComponentProps<typeof DM.Content>["align"];
  side?: ComponentProps<typeof DM.Content>["side"];
  onOpenChange?: (open: boolean) => void;
}

export function DropdownMenu({ trigger, items, align = "start", side = "bottom", onOpenChange }: DropdownMenuProps) {
  return (
    <DM.Root onOpenChange={onOpenChange}>
      <DM.Trigger asChild>{trigger}</DM.Trigger>
      <DM.Portal>
        <DM.Content className={contentCls} align={align} side={side} sideOffset={6}>
          {renderEntries(DM, items)}
        </DM.Content>
      </DM.Portal>
    </DM.Root>
  );
}

export interface ContextMenuProps {
  children: ReactNode;
  /** 惰性生成，右键时才计算 */
  items: MenuEntry[] | (() => MenuEntry[]);
}

export function ContextMenu({ children, items }: ContextMenuProps) {
  return (
    <CM.Root>
      <CM.Trigger asChild>{children}</CM.Trigger>
      <CM.Portal>
        <CM.Content className={contentCls}>
          {renderEntries(CM, typeof items === "function" ? items() : items)}
        </CM.Content>
      </CM.Portal>
    </CM.Root>
  );
}
