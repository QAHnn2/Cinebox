import { cn, IconButton } from "@cinebox/ui";
import { ChevronLeft, ChevronRight } from "lucide-react";
import {
  type DragEvent,
  type MouseEvent,
  type PointerEvent,
  type ReactNode,
  type RefObject,
  useEffect,
  useRef,
  useState,
} from "react";

/**
 * 横向滚动的卡片行（首页分区、演职员、同系列）。
 * 左右按钮按一屏翻页；按住鼠标左右拖动也能滚动，松开后按惯性滑一段。拖动过的那次点击不会打开影片。
 */
export function Shelf({
  title,
  action,
  children,
  itemWidth,
  gap = 20,
  className,
}: {
  title?: ReactNode;
  action?: ReactNode;
  children: ReactNode;
  itemWidth: number;
  gap?: number;
  className?: string;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [edge, setEdge] = useState({ start: true, end: false });
  const update = () => {
    const el = ref.current;
    if (!el) return;
    setEdge({ start: el.scrollLeft <= 4, end: el.scrollLeft + el.clientWidth >= el.scrollWidth - 4 });
  };
  // biome-ignore lint/correctness/useExhaustiveDependencies: 内容变化时重算
  useEffect(update, [children]);
  const drag = useDragScroll(ref);
  const page = (dir: 1 | -1) => {
    const el = ref.current;
    if (el) el.scrollBy({ left: dir * (el.clientWidth - itemWidth), behavior: "smooth" });
  };
  return (
    <section className={cn("group/shelf flex flex-col gap-3", className)}>
      {(title || action) && (
        <div className="flex items-center gap-3 px-8">
          {title && <h2 className="text-title">{title}</h2>}
          <div className="flex-1" />
          {action}
          <div className="flex gap-1 opacity-0 transition-opacity group-hover/shelf:opacity-100">
            <IconButton label="向左" size="sm" disabled={edge.start} onClick={() => page(-1)}>
              <ChevronLeft />
            </IconButton>
            <IconButton label="向右" size="sm" disabled={edge.end} onClick={() => page(1)}>
              <ChevronRight />
            </IconButton>
          </div>
        </div>
      )}
      <div
        ref={ref}
        onScroll={update}
        {...drag.handlers}
        className={cn(
          "flex scroll-px-8 overflow-x-auto px-8 pt-1 pb-3 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden",
          // 拖动和惯性滑动期间关掉吸附，否则会和手动滚动互相拉扯
          drag.active ? "cursor-grabbing select-none" : "snap-x",
        )}
        style={{ gap }}
      >
        {children}
      </div>
    </section>
  );
}

export function ShelfItem({
  width,
  children,
  className,
}: {
  width: number;
  children: ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("shrink-0 snap-start", className)} style={{ width }}>
      {children}
    </div>
  );
}

/** 鼠标按住拖动横向滚动。触摸、触控板本来就能横向滚动，这里只处理鼠标。 */
function useDragScroll(ref: RefObject<HTMLDivElement | null>) {
  const [active, setActive] = useState(false);
  const st = useRef({ down: false, moved: false, x: 0, left: 0, lastX: 0, lastT: 0, v: 0, raf: 0 });
  useEffect(() => () => cancelAnimationFrame(st.current.raf), []);

  const end = () => {
    const s = st.current;
    const el = ref.current;
    s.down = false;
    if (!s.moved || !el) return;
    // 松手后紧接着的 click 由 onClickCapture 吞掉；之后清掉标记，免得误吞下一次（例如键盘回车）
    setTimeout(() => {
      s.moved = false;
    }, 0);
    // 惯性：按松手前的速度继续滑，逐帧衰减
    const step = () => {
      s.v *= 0.92;
      if (Math.abs(s.v) < 0.05) {
        setActive(false);
        return;
      }
      el.scrollLeft -= s.v * 16;
      s.raf = requestAnimationFrame(step);
    };
    s.raf = requestAnimationFrame(step);
  };

  const handlers = {
    onPointerDown: (e: PointerEvent<HTMLDivElement>) => {
      if (e.pointerType !== "mouse" || e.button !== 0) return;
      const s = st.current;
      cancelAnimationFrame(s.raf);
      Object.assign(s, {
        down: true,
        moved: false,
        x: e.clientX,
        left: e.currentTarget.scrollLeft,
        lastX: e.clientX,
        lastT: e.timeStamp,
        v: 0,
      });
    },
    onPointerMove: (e: PointerEvent<HTMLDivElement>) => {
      const s = st.current;
      if (!s.down) return;
      const dx = e.clientX - s.x;
      if (!s.moved) {
        if (Math.abs(dx) < 5) return;
        s.moved = true;
        setActive(true);
        e.currentTarget.setPointerCapture(e.pointerId);
      }
      e.currentTarget.scrollLeft = s.left - dx;
      const dt = e.timeStamp - s.lastT;
      if (dt > 0) s.v = (e.clientX - s.lastX) / dt;
      s.lastX = e.clientX;
      s.lastT = e.timeStamp;
    },
    onPointerUp: end,
    onPointerCancel: end,
    onLostPointerCapture: () => st.current.down && end(),
    // 拖动后的这次点击不算点击
    onClickCapture: (e: MouseEvent) => {
      if (st.current.moved) {
        e.preventDefault();
        e.stopPropagation();
        st.current.moved = false;
      }
    },
    // 图片、链接的原生拖拽会打断拖动滚动
    onDragStart: (e: DragEvent) => e.preventDefault(),
  };
  return { active, handlers };
}
