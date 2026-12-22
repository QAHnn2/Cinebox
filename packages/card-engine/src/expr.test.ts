import assert from "node:assert/strict";
import { test } from "node:test";
import { compile, references } from "./expr.ts";

const m = {
  resolution: 2160,
  rating: 7.4,
  hdr: "DV",
  offline: false,
  favorite: true,
  genres: ["科幻"],
  year: null,
};

test("比较与逻辑", () => {
  assert.equal(compile("resolution >= 2160 && !offline")(m), true);
  assert.equal(compile("rating > 8 || favorite")(m), true);
  assert.equal(compile("rating > 8 && favorite")(m), false);
  assert.equal(compile('hdr == "DV"')(m), true);
  assert.equal(compile("genres.length > 0")(m), true);
  assert.equal(compile("(rating >= 7) && (resolution < 4000)")(m), true);
});

test("缺失值不满足比较", () => {
  assert.equal(compile("year > 2000")(m), false);
  assert.equal(compile("year == null")(m), true);
  assert.equal(compile("missing > 1")(m), false);
});

test("语法错误会抛出", () => {
  assert.throws(() => compile("rating >"));
  assert.throws(() => compile("rating > 1 )"));
  assert.throws(() => compile("alert(1)"));
  assert.throws(() => compile("a = 1"));
});

test("引用的字段", () => {
  assert.deepEqual(references("rating > 8 && genres.length"), ["rating", "genres"]);
});
