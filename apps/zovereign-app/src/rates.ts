const STORAGE_KEY = "zovereign.saved-rates.v1";

export const DEFAULT_RATES: Record<string, number> = {
  "kas-zkas": 0.5,
  "btc-zkas": 0.5,
  "xmr-zkas": 0.5,
  "zec-zkas": 0.5,
  "zmr-zkas": 0.5,
  "usdt-zkas": 0.5,
};

export function defaultRate(pair: string): number {
  return DEFAULT_RATES[pair] ?? 0.5;
}

export function loadSavedRates(): Record<string, number> {
  const next = { ...DEFAULT_RATES };
  if (typeof localStorage === "undefined") return next;
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return next;
    const parsed = JSON.parse(raw) as Record<string, unknown>;
    for (const [pair, value] of Object.entries(parsed)) {
      if (typeof value === "number" && Number.isFinite(value) && value > 0) {
        next[pair] = value;
      }
    }
  } catch {
    return next;
  }
  return next;
}

export function saveRate(pair: string, rate: number): Record<string, number> {
  const rates = loadSavedRates();
  if (Number.isFinite(rate) && rate > 0) {
    rates[pair] = rate;
    if (typeof localStorage !== "undefined") {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(rates));
    }
  }
  return rates;
}

export function rateFor(pair: string, rates: Record<string, number>): number {
  const value = rates[pair];
  return typeof value === "number" && Number.isFinite(value) && value > 0
    ? value
    : defaultRate(pair);
}
