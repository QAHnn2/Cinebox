import type { Meta, StoryObj } from "@storybook/react-vite";
import { Clapperboard, Play } from "lucide-react";
import { useState } from "react";
import { MediaCard } from "../card/media-card";
import { BackdropCard, CollectionCard, PersonCard, PosterCard } from "../card/presets";
import {
  CardAction,
  CardBadge,
  CardFallback,
  CardMedia,
  CardMeta,
  CardOverlay,
  CardRating,
  CardTitle,
} from "../card/primitives";
import type { MovieCardData } from "../card/types";
import { Slider } from "../components/slider";
import { sampleCollections, sampleMovies, samplePeople } from "./sample-data";

const meta: Meta = { title: "卡片/全部卡片" };
export default meta;

const [first] = sampleMovies as [MovieCardData, ...MovieCardData[]];

/** 海报墙：拖动滑杆调节卡片宽度，列数自动计算 */
export const PosterWall: StoryObj = {
  name: "海报墙",
  render: () => {
    const [width, setWidth] = useState(180);
    const [selected, setSelected] = useState<Set<number>>(new Set());
    return (
      <div className="flex flex-col gap-6">
        <div className="flex items-center gap-3 text-caption text-secondary">
          卡片宽度 <Slider label="卡片宽度" value={width} min={120} max={280} onValueChange={setWidth} />
          <span className="tabular">{width}px</span>
        </div>
        <div
          className="grid gap-x-5 gap-y-7"
          style={{ gridTemplateColumns: `repeat(auto-fill, minmax(${width}px, 1fr))` }}
        >
          {sampleMovies.map((m) => (
            <PosterCard
              key={m.id}
              movie={m}
              selected={selected.has(m.id)}
              selectable={selected.size > 0}
              onToggleSelect={() =>
                setSelected((s) => {
                  const n = new Set(s);
                  n.has(m.id) ? n.delete(m.id) : n.add(m.id);
                  return n;
                })
              }
              onClick={(e) => {
                if (e.ctrlKey) {
                  e.preventDefault();
                  setSelected((s) => new Set(s).add(m.id));
                }
              }}
            />
          ))}
        </div>
        <p className="text-caption text-tertiary">Ctrl + 点击进入多选；悬停查看操作；Tab 键查看焦点样式。</p>
      </div>
    );
  },
};

export const Backdrops: StoryObj = {
  name: "横幅卡（继续观看）",
  render: () => (
    <div className="grid grid-cols-[repeat(auto-fill,minmax(320px,1fr))] gap-5">
      {sampleMovies.slice(0, 4).map((m, i) => (
        <BackdropCard
          key={m.id}
          movie={{ ...m, progress: [0.2, 0.65, 0.42, 0.9][i] }}
          note={`剩余 ${[96, 41, 45, 8][i]} 分钟`}
        />
      ))}
    </div>
  ),
};

export const People: StoryObj = {
  name: "人物卡",
  render: () => (
    <div className="flex flex-col gap-8">
      <div className="grid grid-cols-[repeat(auto-fill,112px)] gap-5">
        {samplePeople.map((p) => (
          <PersonCard key={p.id} person={p} />
        ))}
      </div>
      <div className="grid grid-cols-[repeat(auto-fill,150px)] gap-5">
        {samplePeople.map((p) => (
          <PersonCard key={p.id} person={p} shape="portrait" />
        ))}
      </div>
    </div>
  ),
};

export const Collections: StoryObj = {
  name: "系列卡",
  render: () => (
    <div className="grid grid-cols-[repeat(auto-fill,200px)] gap-5">
      {sampleCollections.map((c) => (
        <CollectionCard key={c.id} collection={c} />
      ))}
    </div>
  ),
};

/**
 * 用积木现场拼一张新卡片：横版剧照 + 左上角类型 + 内嵌标题。
 * 这就是"新增卡片样式不用从头写"的方式。
 */
export const ComposeYourOwn: StoryObj = {
  name: "自己拼一张卡片",
  render: () => (
    <div className="grid w-[640px] grid-cols-2 gap-5">
      {sampleMovies.slice(0, 2).map((m) => (
        <MediaCard
          key={m.id}
          aspect="backdrop"
          media={<CardMedia image={m.backdrop} alt={m.title} fallback={<CardFallback title={m.title} />} />}
          topLeft={
            <CardBadge tone="light">
              <Clapperboard className="mr-1 size-3" />
              {m.genres[0]}
            </CardBadge>
          }
          topRight={<CardRating value={m.rating} style="number" />}
          hover={
            <CardOverlay>
              <CardAction primary label="播放" icon={<Play />} />
            </CardOverlay>
          }
          footer={
            <>
              <CardTitle>{m.title}</CardTitle>
              <CardMeta items={[m.originalTitle, m.year]} />
            </>
          }
        />
      ))}
    </div>
  ),
};

export const States: StoryObj = {
  name: "海报卡状态",
  render: () => (
    <div className="grid grid-cols-[repeat(5,170px)] gap-5">
      {[
        { label: "默认", movie: first },
        { label: "看过", movie: { ...first, played: true } },
        { label: "有进度", movie: { ...first, progress: 0.6 } },
        { label: "离线", movie: { ...first, offline: true } },
        { label: "无海报", movie: { ...first, poster: undefined } },
      ].map(({ label, movie }) => (
        <div key={label} className="flex flex-col gap-2">
          <span className="text-caption text-tertiary">{label}</span>
          <PosterCard movie={movie} />
        </div>
      ))}
    </div>
  ),
};
