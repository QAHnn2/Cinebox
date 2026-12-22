import { Kbd } from "@cinebox/ui";
import { FolderPlus, Search, Sparkles } from "lucide-react";
import { AddLibraryButton } from "../components/AddLibrary";

/** 首次启动：没有媒体库时的欢迎页。规范见 docs/02-交互与视觉设计.md §5.5。拖放由外壳统一处理。 */
export function Welcome() {
  return (
    <div className="relative flex min-h-full items-center justify-center overflow-hidden p-10">
      {/* 背景：缓慢漂移的暖色光斑，营造影院氛围 */}
      <div
        aria-hidden
        className="pointer-events-none absolute -top-1/3 left-1/2 h-[720px] w-[1100px] -translate-x-1/2 rounded-full opacity-60 blur-[120px]"
        style={{
          background:
            "radial-gradient(closest-side, color-mix(in srgb, var(--accent) 22%, transparent), transparent)",
        }}
      />

      <div className="relative flex max-w-[560px] flex-col items-center text-center">
        <PosterFan />
        <h1 className="mt-10 text-display tracking-tight text-balance">把硬盘里的电影，整理成一面海报墙</h1>
        <p className="mt-4 text-body text-secondary text-pretty">
          添加存放电影的文件夹，Cinebox 会识别影片，读取同目录下的海报、剧照与 NFO
          简介。视频文件只读，不会被修改。
        </p>
        <div className="mt-8 flex items-center gap-3">
          <AddLibraryButton />
        </div>
        <div className="mt-10 grid w-full grid-cols-3 gap-3 text-left">
          <Tip icon={<FolderPlus />} title="拖入即可添加">
            把文件夹拖进窗口
          </Tip>
          <Tip icon={<Search />} title="拼音搜索">
            <span className="flex items-center gap-1">
              <Kbd>Ctrl K</Kbd> 输入 xjcy
            </span>
          </Tip>
          <Tip icon={<Sparkles />} title="兼容 NFO">
            读取已有的海报与元数据
          </Tip>
        </div>
      </div>
    </div>
  );
}

function Tip({ icon, title, children }: { icon: React.ReactNode; title: string; children: React.ReactNode }) {
  return (
    <div className="flex flex-col gap-1 rounded-lg border border-border-subtle bg-raised/60 p-3.5 [&>svg]:size-4 [&>svg]:text-accent">
      {icon}
      <div className="mt-1 text-body font-medium">{title}</div>
      <div className="text-caption text-tertiary">{children}</div>
    </div>
  );
}

/** 三张错位的抽象海报，作为欢迎页主视觉 */
function PosterFan() {
  const cards = [
    { rot: -12, x: -88, hue: 18, delay: "0ms" },
    { rot: 10, x: 88, hue: 210, delay: "80ms" },
    { rot: 0, x: 0, hue: 38, delay: "160ms" },
  ];
  return (
    <div className="relative h-[184px] w-[300px]">
      {cards.map((c) => (
        // 外层负责摆放角度，内层负责入场动画，避免动画的 transform 覆盖摆放角度
        <div
          key={c.hue}
          className="absolute top-0 left-1/2 h-[180px] w-[120px]"
          style={{ transform: `translateX(calc(-50% + ${c.x}px)) rotate(${c.rot}deg)` }}
        >
          <div
            className="relative size-full overflow-hidden rounded-md shadow-[0_20px_40px_rgb(0_0_0/0.45)] ring-1 ring-white/10 animate-[cbx-pop-in_var(--motion-slow)_var(--ease-emphasized)_both]"
            style={{
              background: `linear-gradient(160deg, oklch(0.55 0.12 ${c.hue}), oklch(0.2 0.05 ${c.hue + 40}))`,
              animationDelay: c.delay,
            }}
          >
            <div className="absolute inset-x-3 bottom-3 flex flex-col gap-1.5">
              <div className="h-2 w-3/4 rounded-full bg-white/70" />
              <div className="h-1.5 w-1/2 rounded-full bg-white/35" />
            </div>
            <div className="absolute top-3 right-3 size-8 rounded-full bg-white/15" />
          </div>
        </div>
      ))}
    </div>
  );
}
