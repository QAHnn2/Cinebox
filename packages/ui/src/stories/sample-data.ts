import type { CollectionCardData, MovieCardData, PersonCardData } from "../card/types";

/*
 * Storybook 示例数据。图片来自 pnpm testdata 生成的 showcase 库，
 * 文件夹名与 tools/gen-testdata/src/showcase.ts 中的片名一致。
 */

const img = (folder: string, file = "poster.jpg") => ({
  src: `/testdata/showcase/${encodeURIComponent(folder)}/${file}`,
});

function movie(partial: Partial<MovieCardData> & Pick<MovieCardData, "id" | "title">): MovieCardData {
  return { genres: [], played: false, favorite: false, offline: false, fileCount: 1, ...partial };
}

export const sampleMovies: MovieCardData[] = [
  movie({
    id: 1,
    title: "大都会",
    originalTitle: "Metropolis",
    year: 1927,
    runtimeMin: 153,
    rating: 8.3,
    genres: ["科幻", "剧情"],
    poster: img("Metropolis (1927)"),
    backdrop: img("Metropolis (1927)", "fanart.jpg"),
    resolution: 2160,
    resolutionLabel: "4K",
    hdr: "HDR10",
    favorite: true,
    fileCount: 2,
  }),
  movie({
    id: 2,
    title: "诺斯费拉图",
    originalTitle: "Nosferatu",
    year: 1922,
    runtimeMin: 94,
    rating: 7.8,
    genres: ["恐怖", "奇幻"],
    poster: img("Nosferatu (1922)"),
    backdrop: img("Nosferatu (1922)", "fanart.jpg"),
    played: true,
    resolution: 1080,
    resolutionLabel: "1080p",
  }),
  movie({
    id: 3,
    title: "将军号",
    originalTitle: "The General",
    year: 1926,
    runtimeMin: 78,
    rating: 8.1,
    genres: ["喜剧", "动作"],
    poster: img("The General (1926)"),
    backdrop: img("The General (1926)", "fanart.jpg"),
    progress: 0.42,
  }),
  movie({
    id: 4,
    title: "卡里加利博士的小屋",
    originalTitle: "The Cabinet of Dr. Caligari",
    year: 1920,
    runtimeMin: 76,
    rating: 8.0,
    genres: ["恐怖", "悬疑"],
    poster: img("The Cabinet of Dr. Caligari (1920)"),
    backdrop: img("The Cabinet of Dr. Caligari (1920)", "fanart.jpg"),
  }),
  movie({
    id: 5,
    title: "活死人之夜",
    originalTitle: "Night of the Living Dead",
    year: 1968,
    runtimeMin: 96,
    rating: 7.8,
    genres: ["恐怖"],
    poster: img("Night of the Living Dead (1968)"),
    offline: true,
  }),
  movie({
    id: 6,
    title: "一部没有海报的电影，片名还很长",
    year: 2019,
    runtimeMin: 121,
    rating: 6.4,
    genres: ["剧情"],
  }),
];

export const samplePeople: PersonCardData[] = [
  {
    id: 1,
    name: "巴斯特·基顿",
    originalName: "Buster Keaton",
    subtitle: "Johnnie Gray",
    photo: { src: "/testdata/_pool/people/buster-keaton.jpg" },
  },
  {
    id: 2,
    name: "弗里茨·朗",
    originalName: "Fritz Lang",
    subtitle: "导演",
    photo: { src: "/testdata/_pool/people/fritz-lang.jpg" },
  },
  { id: 3, name: "布丽吉特·赫尔姆", originalName: "Brigitte Helm", subtitle: "Maria" },
  {
    id: 4,
    name: "Max Schreck",
    subtitle: "Count Orlok",
    photo: { src: "/testdata/_pool/people/max-schreck.jpg" },
  },
];

export const sampleCollections: CollectionCardData[] = [
  {
    id: 1,
    name: "巴斯特·基顿喜剧",
    itemCount: 3,
    playedCount: 1,
    posters: [img("The General (1926)"), img("Sherlock Jr. (1924)"), img("Steamboat Bill, Jr. (1928)")],
  },
  { id: 2, name: "空的系列", itemCount: 0, posters: [] },
];
