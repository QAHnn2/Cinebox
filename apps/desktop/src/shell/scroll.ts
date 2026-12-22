import { createContext, type RefObject, useContext } from "react";

/** 主内容区的滚动容器，虚拟列表需要它 */
export const ScrollContext = createContext<RefObject<HTMLElement | null>>({ current: null });

export const useScrollContainer = () => useContext(ScrollContext);
