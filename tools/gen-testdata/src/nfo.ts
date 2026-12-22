import type { MovieSpec } from "./types";

/*
 * 生成 Kodi / Jellyfin 兼容的 movie.nfo。
 * 参考 https://kodi.wiki/view/NFO_files/Movies
 */

const esc = (s: string) =>
  s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

function tag(name: string, value: string | number | undefined, indent = "  "): string {
  if (value === undefined || value === "") return "";
  return `${indent}<${name}>${esc(String(value))}</${name}>\n`;
}

export function buildNfo(m: MovieSpec): string {
  let x = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<movie>\n`;
  x += tag("title", m.title);
  x += tag("originaltitle", m.originalTitle);
  x += tag("sorttitle", m.sortTitle);
  x += tag("year", m.year);
  x += tag("premiered", m.premiered);
  x += tag("runtime", m.runtime);
  x += tag("mpaa", m.mpaa);
  x += tag("tagline", m.tagline);
  x += tag("plot", m.plot);
  x += tag("outline", m.plot?.split("。")[0]);

  if (m.rating) {
    x += `  <ratings>\n    <rating name="${esc(m.rating.source)}" max="10" default="true">\n`;
    x += tag("value", m.rating.value.toFixed(1), "      ");
    x += tag("votes", m.rating.votes, "      ");
    x += `    </rating>\n  </ratings>\n`;
  }
  if (m.userrating !== undefined) x += tag("userrating", m.userrating);
  if (m.playcount !== undefined) x += tag("playcount", m.playcount);
  x += tag("lastplayed", m.lastplayed);
  if (m.imdb) x += `  <uniqueid type="imdb" default="true">${esc(m.imdb)}</uniqueid>\n`;

  for (const g of m.genres) x += tag("genre", g);
  for (const t of m.tags ?? []) x += tag("tag", t);
  for (const c of m.countries ?? []) x += tag("country", c);
  for (const s of m.studios ?? []) x += tag("studio", s);
  for (const d of m.directors) x += tag("director", d.name);
  for (const w of m.writers ?? []) x += tag("credits", w.name);

  if (m.set) {
    x += `  <set>\n${tag("name", m.set.name, "    ")}${tag("overview", m.set.overview, "    ")}  </set>\n`;
  }

  m.cast.forEach((a, i) => {
    x += `  <actor>\n${tag("name", a.name, "    ")}${tag("role", a.role, "    ")}${tag("order", i, "    ")}  </actor>\n`;
  });

  if (m.video) {
    const v = m.video;
    x += `  <fileinfo>\n    <streamdetails>\n      <video>\n`;
    x += tag("codec", v.codec, "        ");
    x += tag("aspect", (v.width / v.height).toFixed(2), "        ");
    x += tag("width", v.width, "        ");
    x += tag("height", v.height, "        ");
    if (m.runtime) x += tag("durationinseconds", m.runtime * 60, "        ");
    x += tag("hdrtype", v.hdr, "        ");
    x += `      </video>\n`;
    for (const a of v.audio) {
      x += `      <audio>\n${tag("codec", a.codec, "        ")}${tag("language", a.language, "        ")}${tag("channels", a.channels, "        ")}      </audio>\n`;
    }
    for (const s of v.subtitles)
      x += `      <subtitle>\n${tag("language", s, "        ")}      </subtitle>\n`;
    x += `    </streamdetails>\n  </fileinfo>\n`;
  }

  x += tag("dateadded", new Date().toISOString().slice(0, 19).replace("T", " "));
  x += `</movie>\n`;
  return x;
}
