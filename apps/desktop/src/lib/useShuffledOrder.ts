import { useMemo, useRef, useState } from "react";
import { idSetKey, randomUint32, shuffleSecure } from "./random";

interface ShuffleState {
  nonce: number;
  key: string;
  source: readonly number[];
  order: number[];
}

/**
 * 随机排序状态。
 * - active 为 false 时原样返回列表；
 * - active 时按 nonce 决定是否重新洗牌：每次调用 reshuffle() 都会换一个新的 nonce（React state），
 *   nonce 在 useMemo 依赖里，所以点击后立刻重新渲染并重新洗牌；
 * - 同一 nonce 下列表内容不变（即使后端重新查询、顺序变化）时保持上次洗牌结果，
 *   避免刷新数据时顺序自己跳动；列表内容变化（筛选、扫描增删）时重新洗牌。
 */
export function useShuffledOrder(ids: readonly number[] | undefined, active: boolean) {
  const [nonce, setNonce] = useState(0);
  const stateRef = useRef<ShuffleState | null>(null);

  const order = useMemo<number[]>(() => {
    const list = ids ?? [];
    if (!active) {
      stateRef.current = null;
      return list as number[];
    }
    const prev = stateRef.current;
    if (prev && prev.nonce === nonce) {
      if (prev.source === list) return prev.order;
      const key = idSetKey(list);
      if (prev.key === key) {
        stateRef.current = { ...prev, source: list };
        return prev.order;
      }
      const next = shuffleSecure(list);
      stateRef.current = { nonce, key, source: list, order: next };
      return next;
    }
    const next = shuffleSecure(list);
    stateRef.current = { nonce, key: idSetKey(list), source: list, order: next };
    return next;
  }, [ids, active, nonce]);

  const reshuffle = () => {
    // nonce 本身也取自系统熵（crypto.getRandomValues），并保证与上一次不同，确保一定会重新洗牌
    setNonce((prev) => {
      let n = randomUint32();
      while (n === prev) n = randomUint32();
      return n;
    });
  };

  return { order, reshuffle };
}