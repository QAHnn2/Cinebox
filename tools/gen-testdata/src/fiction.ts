import type { CastMember, MovieSpec, VideoSpec } from "./types";
import type { Rng } from "./util";

/*
 * 虚构影片生成。固定随机种子，同样的参数每次结果相同。
 * 关系设计：人物从固定的人物池中抽取，保证"同一演员出演多部"；约 10% 属于系列。
 */

const zhA = [
  "暗夜",
  "星海",
  "迷城",
  "归途",
  "风暴",
  "无声",
  "长河",
  "孤岛",
  "烈火",
  "寂静",
  "破晓",
  "深渊",
  "白昼",
  "雪国",
  "南方",
  "末日",
  "镜像",
  "锈色",
  "失重",
  "霓虹",
  "夏至",
  "沙丘",
  "回声",
  "边境",
  "海雾",
  "北纬",
  "流星",
  "孤城",
  "零点",
  "黑匣",
];
const zhB = [
  "之心",
  "边缘",
  "密码",
  "行动",
  "往事",
  "迷踪",
  "传说",
  "彼岸",
  "协议",
  "法则",
  "疑云",
  "旅人",
  "追凶",
  "信号",
  "列车",
  "来客",
  "档案",
  "裂缝",
  "旋律",
  "猎手",
  "回响",
  "迷宫",
  "时刻",
  "秘境",
];
const enA = [
  "Silent",
  "Last",
  "Crimson",
  "Hollow",
  "Broken",
  "Northern",
  "Electric",
  "Distant",
  "Midnight",
  "Paper",
  "Iron",
  "Golden",
  "Lost",
  "Velvet",
  "Winter",
  "Burning",
  "Quiet",
  "Wild",
  "Shattered",
  "Endless",
];
const enB = [
  "Horizon",
  "Signal",
  "Harbor",
  "Protocol",
  "Garden",
  "Frontier",
  "Echo",
  "Kingdom",
  "Passage",
  "Witness",
  "Shore",
  "Archive",
  "Orbit",
  "Station",
  "River",
  "Mirror",
  "Code",
  "Summer",
  "Engine",
  "Covenant",
];

const surnames = [
  "王",
  "李",
  "张",
  "刘",
  "陈",
  "杨",
  "赵",
  "黄",
  "周",
  "吴",
  "徐",
  "孙",
  "胡",
  "朱",
  "高",
  "林",
  "何",
  "郭",
  "马",
  "罗",
  "梁",
  "宋",
  "郑",
  "谢",
  "韩",
  "唐",
  "冯",
  "于",
  "董",
  "萧",
  "程",
  "曹",
  "袁",
  "邓",
  "许",
  "傅",
  "沈",
  "曾",
  "彭",
  "吕",
];
const given = [
  "子涵",
  "浩然",
  "一诺",
  "思远",
  "雨桐",
  "梓萱",
  "宇轩",
  "欣怡",
  "俊杰",
  "若曦",
  "晓峰",
  "嘉怡",
  "明哲",
  "诗雨",
  "天佑",
  "静怡",
  "文博",
  "佳琪",
  "志强",
  "婉清",
  "建国",
  "秀英",
  "海涛",
  "丽娜",
  "云飞",
  "梦瑶",
  "泽宇",
  "雅琴",
];
const firstNames = [
  "James",
  "Emma",
  "Oliver",
  "Sophia",
  "Liam",
  "Mia",
  "Noah",
  "Ava",
  "Lucas",
  "Isla",
  "Ethan",
  "Chloe",
  "Daniel",
  "Grace",
  "Henry",
  "Ruby",
  "Samuel",
  "Alice",
  "Leo",
  "Nora",
  "Hugo",
  "Clara",
  "Felix",
  "Iris",
];
const lastNames = [
  "Walker",
  "Bennett",
  "Hayes",
  "Morgan",
  "Carter",
  "Reed",
  "Brooks",
  "Foster",
  "Hughes",
  "Price",
  "Sullivan",
  "Ward",
  "Fisher",
  "Hale",
  "Lambert",
  "Moreau",
  "Novak",
  "Okafor",
  "Tanaka",
  "Kowalski",
  "Silva",
  "Lindqvist",
  "Rossi",
  "Becker",
];

const genres = [
  "剧情",
  "喜剧",
  "动作",
  "科幻",
  "悬疑",
  "惊悚",
  "爱情",
  "恐怖",
  "冒险",
  "奇幻",
  "犯罪",
  "动画",
  "纪录",
  "战争",
  "历史",
  "音乐",
  "家庭",
  "西部",
];
const countries = [
  "中国大陆",
  "中国香港",
  "中国台湾",
  "美国",
  "英国",
  "法国",
  "日本",
  "韩国",
  "德国",
  "意大利",
  "西班牙",
];
const studios = [
  "北辰影业",
  "长风电影",
  "蓝鲸影视",
  "Northlight Pictures",
  "Harbor Films",
  "Atlas Studios",
  "Meridian Entertainment",
];
const tags = [
  "周末片单",
  "高分冷门",
  "烧脑",
  "治愈",
  "公路片",
  "黑色幽默",
  "女性视角",
  "群像",
  "一镜到底",
  "改编自小说",
];
const roles = [
  "警探",
  "医生",
  "记者",
  "母亲",
  "父亲",
  "少年",
  "船长",
  "杀手",
  "教授",
  "画家",
  "司机",
  "老板",
  "律师",
  "女儿",
  "邻居",
  "陌生人",
  "侦探",
  "将军",
];

export interface FictionPerson {
  name: string;
  /** 在人物照片池中的序号；undefined 表示没有照片 */
  photo?: number;
}

export function makePeople(r: Rng, count: number, photoPool: number): FictionPerson[] {
  const used = new Set<string>();
  const people: FictionPerson[] = [];
  while (people.length < count) {
    const zh = r.chance(0.7);
    let name = zh ? r.pick(surnames) + r.pick(given) : `${r.pick(firstNames)} ${r.pick(lastNames)}`;
    if (used.has(name))
      name = zh ? r.pick(surnames) + r.pick(given).slice(0, 1) + r.pick(given).slice(1) : `${name} Jr.`;
    if (used.has(name)) continue;
    used.add(name);
    people.push({ name, photo: photoPool > 0 && r.chance(0.45) ? r.int(0, photoPool - 1) : undefined });
  }
  return people;
}

function makeVideo(r: Rng): VideoSpec {
  const roll = r.next();
  const height = roll < 0.18 ? 2160 : roll < 0.78 ? 1080 : roll < 0.95 ? 720 : 480;
  const width = Math.round((height * 16) / 9 / 2) * 2;
  return {
    codec: height >= 2160 ? (r.chance(0.8) ? "hevc" : "av1") : r.pick(["h264", "h264", "hevc"] as const),
    width: height === 2160 ? 3840 : width,
    height,
    hdr: height >= 2160 && r.chance(0.6) ? r.pick(["hdr10", "dolbyvision"] as const) : undefined,
    audio: [
      {
        codec: height >= 2160 ? r.pick(["truehd", "eac3"]) : r.pick(["aac", "ac3", "dts"]),
        channels: r.pick([2, 6, 6, 8]),
        language: r.pick(["chi", "eng", "eng", "jpn"]),
      },
      ...(r.chance(0.3) ? [{ codec: "aac", channels: 2, language: "chi" }] : []),
    ],
    subtitles: r.chance(0.6) ? ["chi", "eng"].slice(0, r.int(1, 2)) : [],
  };
}

export interface FictionMovie extends MovieSpec {
  posterIndex?: number;
  backdropIndex?: number;
  versions?: string[];
  hasNfo: boolean;
}

export function makeMovies(
  r: Rng,
  count: number,
  people: FictionPerson[],
  pools: { posters: number; backdrops: number },
): FictionMovie[] {
  const sets = Array.from({ length: Math.ceil(count / 60) }, (_, i) => ({
    name: `${r.pick(zhA)}${r.pick(["三部曲", "系列", "宇宙", "传奇"])}`,
    overview: `虚构的电影系列 #${i + 1}。`,
  }));
  const used = new Set<string>();
  const movies: FictionMovie[] = [];

  for (let i = 0; i < count; i++) {
    const year = Math.round(Math.min(2026, Math.max(1950, r.normal(2008, 14))));
    // 片名 + 年份必须唯一，否则两部影片会写进同一个文件夹
    const base = r.pick(zhA) + r.pick(zhB);
    let title = base;
    for (let n = 2; used.has(`${title}|${year}`); n++) title = `${base}${n}`;
    used.add(`${title}|${year}`);

    const director = r.pick(people);
    const cast: CastMember[] = r
      .sample(people, r.int(4, 12))
      .filter((p) => p !== director)
      .map((p) => ({ name: p.name, role: r.pick(roles) }));
    const rating = Math.round(Math.min(9.7, Math.max(2.5, r.normal(6.8, 1.1))) * 10) / 10;
    const g = r.sample(genres, r.int(1, 3));

    const played = r.chance(0.25);
    movies.push({
      title,
      originalTitle: `The ${r.pick(enA)} ${r.pick(enB)}`,
      year,
      premiered: `${year}-${String(r.int(1, 12)).padStart(2, "0")}-${String(r.int(1, 28)).padStart(2, "0")}`,
      runtime: r.int(78, 175),
      genres: g,
      tags: r.chance(0.2) ? r.sample(tags, r.int(1, 2)) : [],
      countries: [r.pick(countries)],
      studios: [r.pick(studios)],
      plot: `这是一部虚构的${g[0]}片，用于测试。${cast[0]?.name ?? "主角"}饰演的${cast[0]?.role ?? "主角"}卷入了一场意想不到的事件，${cast[1] ? `与${cast[1].name}饰演的${cast[1].role}一起` : "独自"}寻找真相。`,
      rating: { source: "tmdb", value: rating, votes: r.int(50, 90000) },
      directors: [{ name: director.name }],
      writers: r.chance(0.6) ? [{ name: r.pick(people).name }] : [],
      cast,
      set: r.chance(0.1) ? r.pick(sets) : undefined,
      playcount: played ? r.int(1, 3) : undefined,
      lastplayed: played
        ? `${r.int(2023, 2026)}-${String(r.int(1, 12)).padStart(2, "0")}-${String(r.int(1, 28)).padStart(2, "0")} 21:00:00`
        : undefined,
      userrating: played && r.chance(0.5) ? r.int(5, 10) : undefined,
      video: makeVideo(r),
      posterIndex: pools.posters > 0 && r.chance(0.92) ? r.int(0, pools.posters - 1) : undefined,
      backdropIndex: pools.backdrops > 0 && r.chance(0.85) ? r.int(0, pools.backdrops - 1) : undefined,
      versions: r.chance(0.05) ? ["2160p", "1080p"] : undefined,
      hasNfo: r.chance(0.97),
    });
  }
  return movies;
}
