const DECIMALS: Record<string, number> = {
  KAS: 8,
  BTC: 8,
  XMR: 12,
  ZEC: 8,
  ZMR: 8,
  ZKAS: 8,
};

export function decimalsFor(asset: string): number {
  return DECIMALS[asset.toUpperCase()] ?? 8;
}

export function defaultSendAmount(): string {
  return "1";
}

export function defaultReceiveAmount(): string {
  return "0.5";
}

export function toBaseUnits(display: string, asset: string): number | null {
  const trimmed = display.trim();
  if (!/^\d+(\.\d+)?$/.test(trimmed)) return null;
  const decimals = decimalsFor(asset);
  const [wholeRaw, fracRaw = ""] = trimmed.split(".");
  if (fracRaw.length > decimals) return null;
  const whole = wholeRaw.replace(/^0+(?=\d)/, "") || "0";
  const frac = fracRaw.padEnd(decimals, "0");
  const digits = `${whole}${frac}`.replace(/^0+(?=\d)/, "") || "0";
  if (digits.length > 15) return null;
  const value = Number(digits);
  if (!Number.isSafeInteger(value) || value <= 0) return null;
  return value;
}

export function fromBaseUnits(amount: number, asset: string): string {
  const decimals = decimalsFor(asset);
  const negative = amount < 0;
  const abs = Math.abs(Math.trunc(amount));
  const raw = abs.toString().padStart(decimals + 1, "0");
  const whole = raw.slice(0, -decimals) || "0";
  const frac = raw.slice(-decimals).replace(/0+$/, "");
  const formatted = frac ? `${whole}.${frac}` : whole;
  return negative ? `-${formatted}` : formatted;
}

export function formatAmount(amount: number, asset: string): string {
  return `${fromBaseUnits(amount, asset)} ${asset}`;
}
