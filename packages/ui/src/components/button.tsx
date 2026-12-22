import { cva, type VariantProps } from "class-variance-authority";
import type { ButtonHTMLAttributes, ReactNode, Ref } from "react";
import { cn } from "../lib/cn";

export const buttonVariants = cva(
  [
    "inline-flex shrink-0 items-center justify-center gap-2 whitespace-nowrap rounded-md font-medium select-none",
    "transition-[background-color,color,box-shadow,transform] duration-(--motion-fast) ease-standard",
    "active:scale-[0.97] disabled:pointer-events-none disabled:opacity-40",
    "[&_svg]:size-4 [&_svg]:shrink-0",
  ],
  {
    variants: {
      variant: {
        primary: "bg-accent text-accent-contrast hover:bg-accent-hover",
        secondary: "bg-active text-primary hover:bg-[color-mix(in_srgb,var(--text-primary)_14%,transparent)]",
        ghost: "text-secondary hover:bg-hover hover:text-primary",
        outline: "border border-border-strong text-primary hover:bg-hover",
        danger: "bg-danger-soft text-danger hover:bg-danger hover:text-white",
        // 叠在海报、背景图上的按钮
        glass: "bg-white/14 text-on-media backdrop-blur-md hover:bg-white/24",
      },
      size: {
        sm: "h-7 px-2.5 text-caption",
        md: "h-8 px-3 text-body",
        lg: "h-10 px-5 text-body [&_svg]:size-[18px]",
      },
    },
    defaultVariants: { variant: "secondary", size: "md" },
  },
);

export interface ButtonProps
  extends ButtonHTMLAttributes<HTMLButtonElement>,
    VariantProps<typeof buttonVariants> {
  icon?: ReactNode;
  ref?: Ref<HTMLButtonElement>;
}

export function Button({ className, variant, size, icon, children, type = "button", ...props }: ButtonProps) {
  return (
    <button type={type} className={cn(buttonVariants({ variant, size }), className)} {...props}>
      {icon}
      {children}
    </button>
  );
}

const iconButtonSize = { sm: "size-7", md: "size-8", lg: "size-10" } as const;

export interface IconButtonProps extends Omit<ButtonProps, "icon" | "children"> {
  /** 无障碍名称，同时作为默认 title */
  label: string;
  children: ReactNode;
}

export function IconButton({
  className,
  variant = "ghost",
  size = "md",
  label,
  title,
  ...props
}: IconButtonProps) {
  return (
    <Button
      aria-label={label}
      title={title ?? label}
      variant={variant}
      size={size}
      className={cn("px-0", iconButtonSize[size ?? "md"], variant === "glass" && "rounded-full", className)}
      {...props}
    />
  );
}
