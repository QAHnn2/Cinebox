import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { StorybookConfig } from "@storybook/react-vite";
import tailwindcss from "@tailwindcss/vite";

// 示例图片直接取自测试数据（pnpm testdata 生成），不存在时 Storybook 仍可启动，卡片显示生成式封面
const testdata = fileURLToPath(new URL("../../../testdata", import.meta.url));

const config: StorybookConfig = {
  framework: "@storybook/react-vite",
  stories: ["../src/**/*.stories.@(ts|tsx)"],
  staticDirs: existsSync(testdata) ? [{ from: testdata, to: "/testdata" }] : [],
  async viteFinal(cfg) {
    cfg.plugins = [...(cfg.plugins ?? []), tailwindcss()];
    return cfg;
  },
};

export default config;
