import { join } from "node:path";
import { buildNfo } from "./nfo";
import { touch, writeText } from "./util";

/*
 * 边界用例库：覆盖文件名解析、同目录资源、异常 NFO 等情况。
 * 每个用例写入 EXPECTED.md 中的一行，说明扫描器应得到的结果，供 M1 的解析器测试对照。
 * 清单见 docs/05-路线图与测试数据.md §2.4。
 */

interface Case {
  files: string[];
  expect: string;
  /** 需要写入的额外文本文件 */
  text?: Record<string, { content: string; encoding?: BufferEncoding }>;
}

const minimalNfo = (title: string, year?: number) =>
  buildNfo({ title, year, genres: [], directors: [], cast: [] });

// GBK 编码的 NFO：用 latin1 写入预先编码好的字节
const gbkNfoBytes = Buffer.from(
  // <?xml version="1.0" encoding="GBK"?><movie><title>霸王别姬</title><year>1993</year></movie>
  "3c3f786d6c2076657273696f6e3d22312e302220656e636f64696e673d2247424b223f3e3c6d6f7669653e3c7469746c653eb0d4cdf5b1f0bca73c2f7469746c653e3c796561723e313939333c2f796561723e3c2f6d6f7669653e0a",
  "hex",
).toString("latin1");

const cases: Case[] = [
  {
    files: ["星际穿越.Interstellar.2014.2160p.UHD.BluRay.x265.HDR.mkv"],
    expect: "title=星际穿越, original=Interstellar, year=2014, 2160p, hevc, HDR",
  },
  {
    files: ["The Matrix (1999)/The Matrix (1999).mkv"],
    expect: "以文件夹名为准：title=The Matrix, year=1999",
  },
  {
    files: ["Inception.2010.1080p.BluRay.x264-SPARKS.mkv"],
    expect: "title=Inception, year=2010, 去掉发布组 SPARKS",
  },
  {
    files: ["[Movie] 千与千寻 Spirited.Away.2001.BDRip.1080p.mkv"],
    expect: "去掉方括号前缀：title=千与千寻, original=Spirited Away, year=2001",
  },
  {
    files: [
      "Blade Runner 2049 (2017)/Blade Runner 2049 (2017) - 4K.mkv",
      "Blade Runner 2049 (2017)/Blade Runner 2049 (2017) - 1080p.mkv",
    ],
    expect: "同一影片两个版本；片名含 2049 不能误判为年份",
  },
  {
    files: ["Avatar (2009)/Avatar.2009.CD1.avi", "Avatar (2009)/Avatar.2009.CD2.avi"],
    expect: "同一影片两个分段 part=1/2",
  },
  {
    files: ["Kill Bill (2003)/Kill.Bill.2003.part1.mkv", "Kill Bill (2003)/Kill.Bill.2003.part2.mkv"],
    expect: "partN 分段",
  },
  {
    files: ["指环王1：护戒使者.加长版.2001.mkv"],
    expect: "title=指环王1：护戒使者, edition=加长版, year=2001",
  },
  { files: ["Alien.1979.Directors.Cut.1080p.mkv"], expect: "title=Alien, edition=Director's Cut" },
  {
    files: ["Blade.Runner.1982.The.Final.Cut.2160p.mkv"],
    expect: "title=Blade Runner, edition=The Final Cut",
  },
  { files: ["大闹天宫.mp4"], expect: "无年份：title=大闹天宫" },
  {
    files: ["2001太空漫游.2001.A.Space.Odyssey.1968.mkv"],
    expect: "片名以数字开头：title=2001太空漫游, year=1968",
  },
  { files: ["1917.2019.2160p.mkv"], expect: "片名就是年份：title=1917, year=2019" },
  { files: ["2012 (2009)/2012.mkv"], expect: "片名 2012，文件夹给出年份 2009" },
  { files: ["Se7en.1995.mkv"], expect: "title=Se7en, year=1995" },
  { files: ["WALL·E.2008.mkv"], expect: "特殊字符 ·" },
  { files: ["Amélie (2001)/Le Fabuleux Destin d'Amélie Poulain.2001.mkv"], expect: "重音字符与撇号" },
  { files: ["（全角括号）测试影片（2020）.mkv"], expect: "全角括号年份：year=2020" },
  { files: ["🎬 Emoji 电影 (2021).mkv"], expect: "文件名含 emoji" },
  {
    files: ["Mission Impossible - Dead Reckoning Part One (2023).mkv"],
    expect: "片名含 Part One，不应识别为分段",
  },
  { files: ["Ocean's Eleven 2001.mkv"], expect: "无分隔符年份" },
  { files: ["the.shawshank.redemption.1994.720p.mkv"], expect: "全小写：title=The Shawshank Redemption" },
  {
    files: [
      "Poster Test (2015)/Poster Test (2015).mkv",
      "Poster Test (2015)/poster.jpg",
      "Poster Test (2015)/fanart.jpg",
      "Poster Test (2015)/extrafanart/fanart1.jpg",
      "Poster Test (2015)/extrafanart/fanart2.jpg",
      "Poster Test (2015)/clearlogo.png",
    ],
    expect: "同目录图片：主海报 + 主背景 + 2 张额外背景 + Logo（这些图片是 0 字节，应标记为损坏而不崩溃）",
  },
  {
    files: [
      "Named Poster (2016)/Named Poster (2016).mkv",
      "Named Poster (2016)/Named Poster (2016)-poster.jpg",
      "Named Poster (2016)/Named Poster (2016)-fanart.jpg",
    ],
    expect: "<文件名>-poster.jpg 命名的图片（0 字节）",
  },
  {
    files: [
      "Subs (2018)/Subs (2018).mkv",
      "Subs (2018)/Subs (2018).zh.ass",
      "Subs (2018)/Subs (2018).chs.srt",
      "Subs (2018)/Subs (2018).en.forced.srt",
      "Subs (2018)/Subs (2018).简体中文.srt",
    ],
    expect: "外挂字幕 4 条：zh / zh(chs) / en forced / 中文名语言标识",
  },
  {
    files: [
      "Trailers (2019)/Trailers (2019).mkv",
      "Trailers (2019)/trailers/Official Trailer.mp4",
      "Trailers (2019)/Trailers (2019)-trailer.mp4",
      "Trailers (2019)/extras/Behind the Scenes.mkv",
      "Trailers (2019)/featurettes/Making Of.mkv",
    ],
    expect: "1 部影片 + 2 个预告片 + 2 个花絮，不能识别成 5 部影片",
  },
  {
    files: [
      "Sample Ignore (2012)/Sample Ignore (2012).mkv",
      "Sample Ignore (2012)/sample.mkv",
      "Sample Ignore (2012)/Sample Ignore (2012)-sample.mkv",
    ],
    expect: "样片应忽略，只有 1 部",
  },
  {
    files: ["junk/readme.txt", "junk/link.url", "junk/cover.nfo.bak", "junk/Thumbs.db", "junk/desktop.ini"],
    expect: "非视频文件全部忽略",
  },
  {
    files: ["$RECYCLE.BIN/deleted.mkv", ".hidden/hidden.mkv", "@eaDir/synology.mkv", "#recycle/old.mkv"],
    expect: "回收站 / 隐藏目录 / 群晖缩略图目录应跳过",
  },
  {
    files: [
      "BDMV Disc (2010)/BDMV/index.bdmv",
      "BDMV Disc (2010)/BDMV/STREAM/00000.m2ts",
      "BDMV Disc (2010)/BDMV/STREAM/00001.m2ts",
    ],
    expect: "蓝光原盘目录：识别为 1 部影片（P1 支持，此前忽略 STREAM 下的片段）",
  },
  {
    files: ["DVD Disc (2005)/VIDEO_TS/VIDEO_TS.IFO", "DVD Disc (2005)/VIDEO_TS/VTS_01_1.VOB"],
    expect: "DVD 目录：识别为 1 部影片",
  },
  {
    files: [
      "Formats/Old.Movie.1950.avi",
      "Formats/Clip.2020.webm",
      "Formats/Phone.2021.mov",
      "Formats/TV.Record.2015.ts",
      "Formats/Legacy.2003.rmvb",
      "Formats/Mobile.2010.3gp",
      "Formats/Wmv.Film.2006.wmv",
      "Formats/Flash.2008.flv",
      "Formats/HD.2018.m2ts",
      "Formats/Mp4.Film.2017.m4v",
    ],
    expect: "各种扩展名都应识别",
  },
  { files: ["UPPER CASE (2011)/UPPER CASE (2011).MKV"], expect: "大写扩展名" },
  { files: ["Nested/Level1/Level2/Level3/Deep Movie (2013)/Deep Movie (2013).mkv"], expect: "深层嵌套目录" },
  { files: ["Bare Video (2020).mkv"], expect: "无 NFO 的裸文件：仅从文件名识别" },
  {
    files: ["Broken Nfo (2014)/Broken Nfo (2014).mkv"],
    expect: "非法 XML 的 NFO：回退到文件名识别并记录警告",
    text: {
      "Broken Nfo (2014)/movie.nfo": {
        content: "<movie><title>坏掉的 NFO</title><year>2014</year><plot>没有闭合标签",
      },
    },
  },
  {
    files: ["Gbk Nfo (1993)/Gbk Nfo (1993).mkv"],
    expect: "GBK 编码 NFO：title=霸王别姬, year=1993",
    text: { "Gbk Nfo (1993)/movie.nfo": { content: gbkNfoBytes, encoding: "latin1" } },
  },
  {
    files: ["Url Nfo (1997)/Url Nfo (1997).mkv"],
    expect: "NFO 只含一行 IMDb 链接（Kodi 允许）：取 imdb=tt0120338",
    text: { "Url Nfo (1997)/movie.nfo": { content: "https://www.imdb.com/title/tt0120338/\n" } },
  },
  {
    files: ["Named Nfo (2003)/Named Nfo (2003).mkv"],
    expect: "<文件名>.nfo 命名的 NFO",
    text: { "Named Nfo (2003)/Named Nfo (2003).nfo": { content: minimalNfo("按文件名命名的 NFO", 2003) } },
  },
  {
    files: ["Two Movies Same Folder/Movie A (2001).mkv", "Two Movies Same Folder/Movie B (2002).mkv"],
    expect: "同目录两部不同影片，不能合并",
  },
];

/** 超长路径（> 260 字符），Windows 需要 \\?\ 前缀或启用长路径支持 */
function longPathCase(): Case {
  const seg = "Very Long Folder Name For Path Length Testing";
  const dir = Array.from({ length: 5 }, (_, i) => `${seg} ${i + 1}`).join("/");
  return {
    files: [`${dir}/Long Path Movie (2022)/Long Path Movie (2022).mkv`],
    expect: "完整路径超过 260 字符",
  };
}

export function generateEdgeCases(root: string): { files: number; skipped: string[] } {
  const all = [...cases, longPathCase()];
  let files = 0;
  const skipped: string[] = [];
  const lines = ["# 边界用例预期结果", "", "| 文件 | 预期 |", "|---|---|"];
  for (const c of all) {
    try {
      for (const f of c.files) {
        touch(join(root, f));
        files++;
      }
      for (const [p, t] of Object.entries(c.text ?? {})) writeText(join(root, p), t.content, t.encoding);
      lines.push(
        `| \`${c.files[0]}\`${c.files.length > 1 ? ` 等 ${c.files.length} 个` : ""} | ${c.expect} |`,
      );
    } catch (e) {
      skipped.push(`${c.files[0]}: ${(e as Error).message}`);
    }
  }
  writeText(join(root, "EXPECTED.md"), `${lines.join("\n")}\n`);
  return { files, skipped };
}
