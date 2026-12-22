import * as D from "@radix-ui/react-dialog";
import { X } from "lucide-react";
import type { ReactNode } from "react";
import { cn } from "../lib/cn";
import { Button } from "./button";

export interface DialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  description?: ReactNode;
  children?: ReactNode;
  footer?: ReactNode;
  width?: number;
}

export function Dialog({
  open,
  onOpenChange,
  title,
  description,
  children,
  footer,
  width = 480,
}: DialogProps) {
  return (
    <D.Root open={open} onOpenChange={onOpenChange}>
      <D.Portal>
        <D.Overlay className="fixed inset-0 z-50 bg-scrim backdrop-blur-[2px] animate-[cbx-fade-in_var(--motion-base)]" />
        <D.Content
          className="fixed top-1/2 left-1/2 z-50 max-h-[85vh] -translate-x-1/2 -translate-y-1/2 overflow-hidden rounded-lg border border-border-subtle bg-overlay shadow-overlay outline-none animate-[cbx-pop-in_var(--motion-base)_var(--ease-standard)]"
          style={{ width: `min(${width}px, calc(100vw - 48px))` }}
        >
          <div className="flex items-start gap-4 px-6 pt-5 pb-2">
            <div className="min-w-0 flex-1">
              <D.Title className="text-title">{title}</D.Title>
              {description ? (
                <D.Description className="mt-1 text-body text-secondary">{description}</D.Description>
              ) : (
                <D.Description className="sr-only">{title}</D.Description>
              )}
            </div>
            <D.Close asChild>
              <button
                type="button"
                aria-label="关闭"
                className="-mr-2 flex size-7 items-center justify-center rounded-md text-tertiary hover:bg-hover hover:text-primary"
              >
                <X className="size-4" />
              </button>
            </D.Close>
          </div>
          {children && <div className="overflow-y-auto px-6 py-3">{children}</div>}
          {footer && <div className="flex justify-end gap-2 px-6 pt-2 pb-5">{footer}</div>}
        </D.Content>
      </D.Portal>
    </D.Root>
  );
}

export interface ConfirmDialogProps extends Omit<DialogProps, "footer" | "children"> {
  confirmLabel?: string;
  cancelLabel?: string;
  danger?: boolean;
  onConfirm: () => void;
}

export function ConfirmDialog({
  confirmLabel = "确定",
  cancelLabel = "取消",
  danger,
  onConfirm,
  onOpenChange,
  ...props
}: ConfirmDialogProps) {
  return (
    <Dialog
      {...props}
      width={420}
      onOpenChange={onOpenChange}
      footer={
        <>
          <Button variant="ghost" onClick={() => onOpenChange(false)}>
            {cancelLabel}
          </Button>
          <Button
            variant={danger ? "danger" : "primary"}
            className={cn(danger && "bg-danger text-white hover:brightness-110")}
            onClick={() => {
              onConfirm();
              onOpenChange(false);
            }}
          >
            {confirmLabel}
          </Button>
        </>
      }
    />
  );
}
