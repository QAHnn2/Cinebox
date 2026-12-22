import type { CardTemplate } from "./template.tsx";

/*
 * 内置卡片样式。全部用模板描述，没有一行专门的组件代码：
 * 想要新样式，复制一份改改插槽即可；插件也通过同样的 JSON 贡献样式（M3）。
 */

const quality = [
  { type: "badge", bind: "resolutionLabel", when: "resolution >= 2160 && !offline" },
  { type: "badge", bind: "hdrLabel", when: "hdr != null && !offline" },
  { type: "badge", text: "离线", tone: "danger", when: "offline" },
] as const;

export const builtinTemplates: CardTemplate[] = [
  {
    id: "builtin.classic",
    name: "经典",
    description: "海报 + 片名与年份时长，悬停显示播放与收藏",
    entity: "movie",
    aspect: "poster",
    media: { bind: "poster" },
    slots: {
      topLeft: [...quality],
      topRight: [{ type: "rating", bind: "rating" }],
      bottom: [{ type: "progress" }],
      hover: { primary: "play", actions: ["favorite", "more"] },
      footer: [
        { type: "title", bind: "title" },
        { type: "meta", bind: ["year", "runtimeMin|duration"] },
      ],
    },
  },
  {
    id: "builtin.cinema",
    name: "影院",
    description: "片名压在海报上，墙面更整齐，适合大卡片",
    entity: "movie",
    aspect: "poster",
    media: { bind: "poster" },
    slots: {
      topLeft: [...quality],
      topRight: [{ type: "rating", bind: "rating", style: "number" }],
      caption: [
        { type: "text", bind: "title", style: "strong", lines: 2 },
        { type: "text", bind: ["year"] },
      ],
      bottom: [{ type: "progress" }],
      hover: { primary: "play", actions: ["played", "favorite"] },
    },
  },
  {
    id: "builtin.compact",
    name: "紧凑",
    description: "只保留片名和评分，一屏看到更多影片",
    entity: "movie",
    aspect: "poster",
    media: { bind: "poster" },
    slots: {
      topRight: [{ type: "rating", bind: "rating", style: "number", when: "rating >= 8" }],
      bottom: [{ type: "progress" }],
      hover: { primary: "play" },
      footer: [{ type: "title", bind: "title" }],
    },
  },
  {
    id: "builtin.info",
    name: "信息丰富",
    description: "附带原名、类型标签，悬停显示简介",
    entity: "movie",
    aspect: "poster",
    media: { bind: "poster" },
    slots: {
      topLeft: [...quality],
      topRight: [{ type: "rating", bind: "rating" }],
      bottomLeft: [{ type: "favorite" }],
      bottom: [{ type: "progress" }],
      hover: { blocks: [{ type: "text", bind: "overview" }], actions: ["played", "favorite", "more"] },
      footer: [
        { type: "title", bind: "title" },
        { type: "meta", bind: ["originalTitle", "year"] },
        { type: "genres", max: 2 },
      ],
    },
  },
  {
    id: "builtin.minimal",
    name: "极简",
    description: "只有海报，适合纯粹看封面",
    entity: "movie",
    aspect: "poster",
    media: { bind: "poster" },
    slots: {
      topLeft: [{ type: "badge", text: "离线", tone: "danger", when: "offline" }],
      bottom: [{ type: "progress" }],
      hover: { primary: "play" },
    },
  },
];

export const DEFAULT_TEMPLATE_ID = "builtin.classic";

export function findTemplate(id: string | undefined): CardTemplate {
  return builtinTemplates.find((t) => t.id === id) ?? (builtinTemplates[0] as CardTemplate);
}
