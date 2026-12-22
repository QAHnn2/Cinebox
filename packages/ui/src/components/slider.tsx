import * as S from "@radix-ui/react-slider";
import { cn } from "../lib/cn";

export interface SliderProps {
  value: number;
  onValueChange: (v: number) => void;
  min?: number;
  max?: number;
  step?: number;
  label: string;
  className?: string;
}

export function Slider({
  value,
  onValueChange,
  min = 0,
  max = 100,
  step = 1,
  label,
  className,
}: SliderProps) {
  return (
    <S.Root
      className={cn("relative flex h-5 w-28 touch-none select-none items-center", className)}
      value={[value]}
      min={min}
      max={max}
      step={step}
      onValueChange={([v]) => v !== undefined && onValueChange(v)}
      aria-label={label}
    >
      <S.Track className="relative h-1 grow rounded-full bg-active">
        <S.Range className="absolute h-full rounded-full bg-secondary" />
      </S.Track>
      <S.Thumb className="block size-3.5 rounded-full bg-primary shadow-[0_1px_4px_rgb(0_0_0/0.4)] transition-transform hover:scale-115 focus-visible:outline-2 focus-visible:outline-accent" />
    </S.Root>
  );
}
