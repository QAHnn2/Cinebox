import { Toaster as Sonner, toast } from "sonner";

/** 放在应用根部一次。调用 toast("已标记为看过", { action: { label: "撤销", onClick } }) */
export function Toaster({ theme = "dark" }: { theme?: "dark" | "light" }) {
  return (
    <Sonner
      theme={theme}
      position="bottom-right"
      offset={20}
      gap={8}
      toastOptions={{
        style: {
          background: "var(--bg-overlay)",
          border: "1px solid var(--border-subtle)",
          color: "var(--text-primary)",
          boxShadow: "var(--shadow-overlay)",
          fontFamily: "var(--font-sans)",
          borderRadius: "10px",
        },
        actionButtonStyle: { background: "var(--accent)", color: "var(--accent-contrast)" },
      }}
    />
  );
}

export { toast };
