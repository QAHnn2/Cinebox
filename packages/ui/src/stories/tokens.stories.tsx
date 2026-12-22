import type { Meta, StoryObj } from "@storybook/react-vite";

const meta: Meta = { title: "设计令牌/颜色与字体" };
export default meta;

const groups: Record<string, string[]> = {
  背景: ["--bg-base", "--bg-raised", "--bg-overlay", "--bg-sunken", "--bg-hover", "--bg-active"],
  文字: ["--text-primary", "--text-secondary", "--text-tertiary"],
  边框: ["--border-subtle", "--border-strong"],
  强调与状态: ["--accent", "--accent-soft", "--rating", "--success", "--warning", "--danger"],
};

export const Colors: StoryObj = {
  name: "颜色",
  render: () => (
    <div className="flex flex-col gap-8">
      {Object.entries(groups).map(([name, vars]) => (
        <div key={name} className="flex flex-col gap-3">
          <h3 className="text-title">{name}</h3>
          <div className="grid grid-cols-[repeat(auto-fill,160px)] gap-3">
            {vars.map((v) => (
              <div key={v} className="overflow-hidden rounded-md border border-border-subtle">
                <div className="h-16" style={{ background: `var(${v})` }} />
                <div className="bg-raised px-2.5 py-2 font-mono text-micro text-secondary">{v}</div>
              </div>
            ))}
          </div>
        </div>
      ))}
    </div>
  ),
};

export const Typography: StoryObj = {
  name: "字体",
  render: () => (
    <div className="flex flex-col gap-5">
      <div className="text-display">星际穿越 Interstellar</div>
      <div className="text-title-lg">电影 · 1,284 部</div>
      <div className="text-title">演职员</div>
      <p className="max-w-xl text-body text-secondary">
        在不远的未来，地球气候恶化，农作物大面积枯萎。前 NASA
        宇航员库珀接受了一项任务：穿越虫洞，为人类寻找新的家园。
      </p>
      <div className="tabular text-caption text-secondary">2014 · 2小时49分钟 · 58.2 GB</div>
      <div className="text-micro tracking-wide text-tertiary uppercase">4K · HDR10 · Dolby Atmos</div>
    </div>
  ),
};
