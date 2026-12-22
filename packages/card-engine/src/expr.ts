/*
 * 模板里 `when` 条件的迷你表达式语言。只支持比较与逻辑运算，不执行任意代码：
 *
 *   resolution >= 2160 && !offline
 *   rating > 8 || favorite
 *   hdr == "DV"
 *   genres.length > 0
 *
 * 编译一次得到求值函数，渲染时直接调用，开销与手写判断相当。
 */

export type Scope = Record<string, unknown>;
export type Predicate = (scope: Scope) => boolean;

type Tok =
  | { t: "num"; v: number }
  | { t: "str"; v: string }
  | { t: "id"; v: string }
  | { t: "op"; v: string }
  | { t: "lp" }
  | { t: "rp" };

const OPS = ["&&", "||", ">=", "<=", "==", "!=", ">", "<", "!"];

function lex(src: string): Tok[] {
  const out: Tok[] = [];
  let i = 0;
  while (i < src.length) {
    const c = src[i] as string;
    if (/\s/.test(c)) {
      i++;
    } else if (c === "(" || c === ")") {
      out.push(c === "(" ? { t: "lp" } : { t: "rp" });
      i++;
    } else if (/[0-9]/.test(c) || (c === "-" && /[0-9]/.test(src[i + 1] ?? ""))) {
      const m = /^-?\d+(\.\d+)?/.exec(src.slice(i));
      out.push({ t: "num", v: Number(m?.[0]) });
      i += m?.[0].length ?? 1;
    } else if (c === '"' || c === "'") {
      const end = src.indexOf(c, i + 1);
      if (end < 0) throw new Error(`字符串没有闭合：${src}`);
      out.push({ t: "str", v: src.slice(i + 1, end) });
      i = end + 1;
    } else if (/[A-Za-z_]/.test(c)) {
      const m = /^[A-Za-z_][A-Za-z0-9_.]*/.exec(src.slice(i));
      const v = m?.[0] ?? c;
      out.push({ t: "id", v });
      i += v.length;
    } else {
      const op = OPS.find((o) => src.startsWith(o, i));
      if (!op) throw new Error(`无法识别的字符 "${c}"：${src}`);
      out.push({ t: "op", v: op });
      i += op.length;
    }
  }
  return out;
}

type Node =
  | { k: "lit"; v: unknown }
  | { k: "ref"; path: string[] }
  | { k: "not"; e: Node }
  | { k: "bin"; op: string; a: Node; b: Node };

/** 递归下降：or → and → cmp → unary → atom */
function parse(tokens: Tok[], src: string): Node {
  let p = 0;
  const peek = () => tokens[p];
  const isOp = (v: string) => {
    const t = peek();
    return t?.t === "op" && t.v === v;
  };
  const or = (): Node => {
    let a = and();
    while (isOp("||")) {
      p++;
      a = { k: "bin", op: "||", a, b: and() };
    }
    return a;
  };
  const and = (): Node => {
    let a = cmp();
    while (isOp("&&")) {
      p++;
      a = { k: "bin", op: "&&", a, b: cmp() };
    }
    return a;
  };
  const cmp = (): Node => {
    const a = unary();
    const t = peek();
    if (t?.t === "op" && [">=", "<=", "==", "!=", ">", "<"].includes(t.v)) {
      p++;
      return { k: "bin", op: t.v, a, b: unary() };
    }
    return a;
  };
  const unary = (): Node => {
    if (isOp("!")) {
      p++;
      return { k: "not", e: unary() };
    }
    return atom();
  };
  const atom = (): Node => {
    const t = tokens[p++];
    if (!t) throw new Error(`表达式不完整：${src}`);
    if (t.t === "num" || t.t === "str") return { k: "lit", v: t.v };
    if (t.t === "id") {
      if (t.v === "true" || t.v === "false") return { k: "lit", v: t.v === "true" };
      if (t.v === "null") return { k: "lit", v: null };
      return { k: "ref", path: t.v.split(".") };
    }
    if (t.t === "lp") {
      const e = or();
      if (tokens[p++]?.t !== "rp") throw new Error(`缺少右括号：${src}`);
      return e;
    }
    throw new Error(`表达式语法错误：${src}`);
  };
  const n = or();
  if (p < tokens.length) throw new Error(`表达式多余的内容：${src}`);
  return n;
}

function resolve(scope: Scope, path: string[]): unknown {
  let v: unknown = scope;
  for (const k of path) {
    if (v == null) return undefined;
    if (k === "length" && (Array.isArray(v) || typeof v === "string")) return v.length;
    v = (v as Record<string, unknown>)[k];
  }
  return v;
}

function evaluate(n: Node, s: Scope): unknown {
  switch (n.k) {
    case "lit":
      return n.v;
    case "ref":
      return resolve(s, n.path);
    case "not":
      return !evaluate(n.e, s);
    case "bin": {
      if (n.op === "&&") return evaluate(n.a, s) && evaluate(n.b, s);
      if (n.op === "||") return evaluate(n.a, s) || evaluate(n.b, s);
      const a = evaluate(n.a, s) as number | string | null | undefined;
      const b = evaluate(n.b, s) as number | string | null | undefined;
      if (n.op === "==") return a === b || (a == null && b == null);
      if (n.op === "!=") return !(a === b || (a == null && b == null));
      // 比较时缺失值视为不满足，避免 undefined > 5 这类隐式转换
      if (a == null || b == null) return false;
      if (n.op === ">") return a > b;
      if (n.op === ">=") return a >= b;
      if (n.op === "<") return a < b;
      return a <= b;
    }
  }
}

const cache = new Map<string, Predicate>();

/** 编译条件表达式。语法错误时抛出，调用方可在加载模板时提示。 */
export function compile(src: string): Predicate {
  const hit = cache.get(src);
  if (hit) return hit;
  const ast = parse(lex(src), src);
  const fn: Predicate = (s) => !!evaluate(ast, s);
  cache.set(src, fn);
  return fn;
}

/** 表达式引用到的字段（校验模板时检查字段是否存在） */
export function references(src: string): string[] {
  return lex(src)
    .filter((t): t is { t: "id"; v: string } => t.t === "id" && !["true", "false", "null"].includes(t.v))
    .map((t) => t.v.split(".")[0] as string);
}
