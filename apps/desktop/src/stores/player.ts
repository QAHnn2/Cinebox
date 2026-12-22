import { create } from "zustand";
import type { PlayOption } from "../api/types";

export interface BuiltinPlayRequest {
  id: number;
  title: string;
  path: string;
  startMs: number;
  vlcPath: string | null;
  width?: number | null;
  height?: number | null;
  nonce: number;
}

export interface PlayChoiceRequest {
  id: number;
  title: string;
  options: PlayOption[];
  onPick: (kind: PlayOption["kind"]) => Promise<void> | void;
}

interface PlayerState {
  req: BuiltinPlayRequest | null;
  open: (req: Omit<BuiltinPlayRequest, "nonce">) => void;
  close: () => void;
  chooseReq: PlayChoiceRequest | null;
  askChoose: (req: PlayChoiceRequest) => void;
  closeChoose: () => void;
}

let seq = 0;

export const usePlayer = create<PlayerState>((set) => ({
  req: null,
  open: (req) => set({ req: { ...req, nonce: ++seq } }),
  close: () => set({ req: null }),
  chooseReq: null,
  askChoose: (chooseReq) => set({ chooseReq }),
  closeChoose: () => set({ chooseReq: null }),
}));