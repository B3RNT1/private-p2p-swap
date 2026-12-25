const OVERRIDE_KEY = "zovereign.rate-overrides.v1";
const PRICE_KEY = "zovereign.live-prices.v1";
const LEGACY_RATE_KEY = "zovereign.saved-rates.v1";

export const DEFAULT_RATES: Record<string, number> = {
  "kas-zkas": 0.5,
  "btc-zkas": 0.5,
  "xmr-zkas": 0.5,
  "zec-zkas": 0.5,
  "zmr-zkas": 0.5,
  "usdt-zkas": 0.5,
};

export interface CachedCoinPrice {
  usd: number;
  source: string;
}

export interface PriceCache {
  fetchedAt: number;
  live: boolean;
  prices: Record<string, CachedCoinPrice>;
}

export function defaultRate(pair: string): number {
  return DEFAULT_RATES[pair] ?? 0.5;
}

export function loadOverrides(): Record<string, number> {
  return readNumberMap(OVERRIDE_KEY) ?? readNumberMap(LEGACY_RATE_KEY) ?? {};
}

export function saveOverride(pair: string, rate: number): Record<string, number> {
  const overrides = loadOverrides();
  if (Number.isFinite(rate) && rate > 0) {
    overrides[pair] = rate;
    writeJson(OVERRIDE_KEY, overrides);
  }
  return overrides;
}

export function clearOverride(pair: string): Record<string, number> {
  const overrides = loadOverrides();
  delete overrides[pair];
  writeJson(OVERRIDE_KEY, overrides);
  return overrides;
}

export function loadPriceCache(): PriceCache | null {
  if (typeof localStorage === "undefined") return null;
  try {
    const raw = localStorage.getItem(PRICE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as PriceCache;
    if (!parsed || typeof parsed.fetchedAt !== "number" || !parsed.prices) return null;
    return parsed;
  } catch {
    return null;
  }
}

export function savePriceCache(cache: PriceCache): void {
  writeJson(PRICE_KEY, cache);
}

export function livePairRate(
  baseAsset: string,
  prices: Record<string, CachedCoinPrice>,
): number | null {
  const base = prices[baseAsset]?.usd;
  const quote = prices.ZKAS?.usd;
  if (!base || !quote || base <= 0 || quote <= 0) return null;
  const rate = base / quote;
  return Number.isFinite(rate) && rate > 0 ? rate : null;
}

export function effectiveRate(
  pair: string,
  baseAsset: string,
  overrides: Record<string, number>,
  prices: Record<string, CachedCoinPrice>,
): { rate: number; mode: "live" | "cached" | "manual" } {
  const override = overrides[pair];
  if (typeof override === "number" && Number.isFinite(override) && override > 0) {
    return { rate: override, mode: "manual" };
  }
  const live = livePairRate(baseAsset, prices);
  if (live !== null) {
    return { rate: live, mode: "live" };
  }
  return { rate: defaultRate(pair), mode: "manual" };
}

export function formatUsd(amount: number, usd: number | undefined): string | null {
  if (!usd || !Number.isFinite(amount) || amount <= 0) return null;
  const value = amount * usd;
  if (!Number.isFinite(value) || value <= 0) return null;
  if (value >= 1) return `$${value.toFixed(2)}`;
  if (value >= 0.01) return `$${value.toFixed(4)}`;
  return `$${value.toPrecision(3)}`;
}

export function formatUpdatedAgo(fetchedAt: number, now = Date.now()): string {
  const delta = Math.max(0, Math.floor((now - fetchedAt) / 1000));
  if (delta < 60) return "just now";
  if (delta < 3600) return `${Math.floor(delta / 60)}m ago`;
  if (delta < 86400) return `${Math.floor(delta / 3600)}h ago`;
  return `${Math.floor(delta / 86400)}d ago`;
}

function readNumberMap(key: string): Record<string, number> | null {
  if (typeof localStorage === "undefined") return null;
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Record<string, unknown>;
    const next: Record<string, number> = {};
    for (const [pair, value] of Object.entries(parsed)) {
      if (typeof value === "number" && Number.isFinite(value) && value > 0) {
        next[pair] = value;
      }
    }
    return next;
  } catch {
    return null;
  }
}

function writeJson(key: string, value: unknown): void {
  if (typeof localStorage === "undefined") return;
  localStorage.setItem(key, JSON.stringify(value));
}
