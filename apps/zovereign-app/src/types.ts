export type PairId =
  | "kas-zkas"
  | "btc-zkas"
  | "xmr-zkas"
  | "zec-zkas"
  | "zmr-zkas"
  | "usdt-zkas";

export type SwapPath = "happy" | "abort";

export interface AppStatus {
  product: string;
  prototype: string;
  network_badge: string;
  live_rpc_enabled: boolean;
  integration_note: string;
  transport_note: string;
  mainnet_refused: boolean;
}

export interface PairInfo {
  id: string;
  pair: string;
  base_asset: string;
  quote_asset: string;
  construction: string;
  network_guardrails: string;
  status: string;
  live_boundary: string;
}

export interface JournalView {
  path: string;
  json: string;
  state: string | null;
  role: string | null;
  swap_id: string | null;
}

export interface SwapReport {
  pair: string;
  path: string;
  base_asset: string;
  quote_asset: string;
  maker_base: number;
  maker_quote: number;
  taker_base: number;
  taker_quote: number;
  maker_journal: JournalView;
  taker_journal: JournalView;
  transitions: string[];
  honesty_note: string;
}

export interface SessionEvent {
  kind: string;
  ticket: string | null;
  pair: string | null;
  role: string | null;
  step: string | null;
  detail: string | null;
}

export interface CoinPrice {
  asset: string;
  usd: number | null;
  source: string | null;
  live: boolean;
}

export interface LivePrices {
  fetched_at_unix: number;
  prices: CoinPrice[];
  note: string;
}

export interface MakerStatus {
  active: boolean;
  ticket: string | null;
  pair: string | null;
  path: string | null;
  events: SessionEvent[];
  report: SwapReport | null;
  error: string | null;
}
