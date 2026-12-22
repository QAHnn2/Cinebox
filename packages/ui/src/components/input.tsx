import { Search, X } from "lucide-react";
import type { InputHTMLAttributes, ReactNode, Ref } from "react";
import { cn } from "../lib/cn";
import { Kbd } from "./kbd";

const fieldBase = [
  "flex h-8 w-full items-center gap-2 rounded-md border border-border-subtle bg-sunken px-2.5 text-body text-primary",
  "transition-[border-color,box-shadow] duration-(--motion-fast)",
  "focus-within:border-accent focus-within:shadow-[0_0_0_3px_var(--accent-soft)]",
  "has-[input:disabled]:opacity-50",
];

export interface InputProps extends Omit<InputHTMLAttributes<HTMLInputElement>, "prefix"> {
  prefix?: ReactNode;
  suffix?: ReactNode;
  invalid?: boolean;
  ref?: Ref<HTMLInputElement>;
}

export function Input({ className, prefix, suffix, invalid, ...props }: InputProps) {
  return (
    <div className={cn(fieldBase, invalid && "border-danger", className)}>
      {prefix && <span className="flex text-tertiary [&_svg]:size-4">{prefix}</span>}
      <input
        className="h-full min-w-0 flex-1 bg-transparent outline-none placeholder:text-tertiary"
        aria-invalid={invalid || undefined}
        {...props}
      />
      {suffix && <span className="flex text-tertiary [&_svg]:size-4">{suffix}</span>}
    </div>
  );
}

export interface SearchFieldProps extends Omit<InputProps, "prefix" | "suffix" | "onChange"> {
  value: string;
  onValueChange: (value: string) => void;
  /** 显示在右侧的快捷键提示，如 "Ctrl K" */
  shortcut?: string;
}

export function SearchField({
  value,
  onValueChange,
  shortcut,
  placeholder = "搜索",
  ...props
}: SearchFieldProps) {
  return (
    <Input
      type="search"
      value={value}
      placeholder={placeholder}
      onChange={(e) => onValueChange(e.target.value)}
      prefix={<Search />}
      suffix={
        value ? (
          <button
            type="button"
            aria-label="清除"
            className="rounded-sm p-0.5 hover:bg-hover hover:text-primary"
            onClick={() => onValueChange("")}
          >
            <X className="size-3.5" />
          </button>
        ) : shortcut ? (
          <Kbd>{shortcut}</Kbd>
        ) : null
      }
      className="[&_input::-webkit-search-cancel-button]:hidden"
      {...props}
    />
  );
}
