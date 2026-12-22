/*
 * 随机工具：所有随机数都来自 crypto.getRandomValues（系统熵），每次调用都取新的熵，
 * 不使用固定种子，也不复用上一次的结果。
 */

/** 生成 [0, 2^32) 内的随机无符号整数 */
export function randomUint32(): number {
  const buf = new Uint32Array(1);
  crypto.getRandomValues(buf);
  return buf[0] ?? 0;
}

/**
 * 生成 [0, maxExclusive) 内均匀分布的随机整数。
 * 用拒绝采样去掉取模带来的偏差（直接取模会让较小的余数略多出现）。
 */
export function randomBelow(maxExclusive: number): number {
  if (maxExclusive <= 1) return 0;
  const range = 0x1_0000_0000;
  const limit = range - (range % maxExclusive);
  let x = randomUint32();
  while (x >= limit) x = randomUint32();
  return x % maxExclusive;
}

/** Fisher–Yates 洗牌：返回新数组，不修改原数组；每次调用都重新取随机数 */
export function shuffleSecure<T>(items: readonly T[]): T[] {
  const out = items.slice();
  for (let i = out.length - 1; i > 0; i--) {
    const j = randomBelow(i + 1);
    const a = out[i] as T;
    out[i] = out[j] as T;
    out[j] = a;
  }
  return out;
}

/** 与顺序无关的列表指纹：同一批 id 无论后端返回什么顺序，指纹都相同 */
export function idSetKey(ids: readonly number[]): string {
  let h = 0x811c9dc5;
  for (const id of [...ids].sort((a, b) => a - b)) {
    h ^= id;
    h = Math.imul(h, 0x01000193);
  }
  return `${ids.length}:${(h >>> 0).toString(36)}`;
}
