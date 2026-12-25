import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppStatus,
  MakerStatus,
  PairInfo,
  SessionEvent,
  SwapPath,
  SwapReport,
} from "./types";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

const PREVIEW_STATUS: AppStatus = {
  product: "Zovereign Swap",
  prototype: "v0.1 unaudited local/simnet/testnet prototype",
  network_badge: "Simnet / Prototype — Mainnet Refused",
  live_rpc_enabled: false,
  integration_note:
    "Browser preview only. Swap execution requires the Tauri app and the real Rust crates.",
  transport_note:
    "iroh sessions run only inside the native Tauri runtime, not in vite preview.",
  mainnet_refused: true,
};

const PREVIEW_PAIRS: PairInfo[] = [
  {
    id: "kas-zkas",
    pair: "kas-zkas",
    base_asset: "KAS",
    quote_asset: "ZKAS",
    construction: "secp256k1 Schnorr adaptor signatures + Pallas 2-of-2 ZKAS note",
    network_guardrails:
      "accept kaspasim:/kaspatest: and zkassim:/zkastest:; reject kaspa: and zkas:",
    status:
      "local/simnet protocol simulation; live RPC/node integration is a documented boundary",
    live_boundary:
      "Kaspa wRPC + ZKAS gRPC / RKKasZkasSwap VM path is not wired in this prototype",
  },
  {
    id: "btc-zkas",
    pair: "btc-zkas",
    base_asset: "BTC",
    quote_asset: "ZKAS",
    construction: "Bitcoin Taproot/Schnorr adaptor signatures + Pallas 2-of-2 ZKAS note",
    network_guardrails:
      "accept tb1/bcrt1 (and prototype btctest:/btcreg:/btcsign:); reject bc1 and legacy 1/3",
    status:
      "local/simnet protocol simulation; live RPC/node integration is a documented boundary",
    live_boundary:
      "Bitcoin Core/signet RPC and Taproot script execution are not wired in this prototype",
  },
  {
    id: "xmr-zkas",
    pair: "xmr-zkas",
    base_asset: "XMR",
    quote_asset: "ZKAS",
    construction: "Ed25519 cross-curve adaptor simulation + Pallas 2-of-2 ZKAS note",
    network_guardrails: "accept stagenet 5/7, testnet 9/A/B, and xmrsim:; reject mainnet 4/8",
    status:
      "local/simnet protocol simulation; live RPC/node integration is a documented boundary",
    live_boundary:
      "monerod/wallet-rpc and live CLSAG spend proofs are not wired in this prototype",
  },
  {
    id: "zec-zkas",
    pair: "zec-zkas",
    base_asset: "ZEC",
    quote_asset: "ZKAS",
    construction: "transparent ZEC timelock-leg adaptor simulation + Pallas 2-of-2 ZKAS note",
    network_guardrails:
      "accept utest1/ztestsapling/tm/t2 (and prototype zectest:/zecreg:); reject u1/zs1/t1/t3",
    status:
      "local/simnet protocol simulation; live RPC/node integration is a documented boundary",
    live_boundary:
      "zcashd/zebrad RPC, Orchard proving, and live transparent scripts are not wired in this prototype",
  },
  {
    id: "zmr-zkas",
    pair: "zmr-zkas",
    base_asset: "ZMR",
    quote_asset: "ZKAS",
    construction:
      "coordinated Orchard 2-of-2 note simulation; SPEC §4.1 notes neither chain has script timelocks",
    network_guardrails: "accept nutest1/ntestsapling/nm/n2 and zmrsim:; reject nu1/N1/N3/ns",
    status:
      "local/simnet protocol simulation; live RPC/node integration is a documented boundary",
    live_boundary:
      "zecnerod RPC and live RedPallas adaptor research are not wired; this is not a trustless mainnet construction",
  },
  {
    id: "usdt-zkas",
    pair: "usdt-zkas",
    base_asset: "USDT",
    quote_asset: "ZKAS",
    construction: "adaptor-compatible ERC-20 HTLC simulation + Pallas 2-of-2 ZKAS note",
    network_guardrails:
      "accept usdtsim:/sepolia:/erc20test:/usdttest:; reject usdt:/eth:/ethereum: and mainnet Ethereum/Tron/Omni USDT prefixes",
    status:
      "local/simnet protocol simulation; live RPC/node integration is a documented boundary",
    live_boundary:
      "live Ethereum/Sepolia RPC and ERC-20 HTLC contract deployment are not wired in this prototype",
  },
];

function previewOnly(): never {
  throw new Error(
    "This browser preview cannot run swaps. Launch the Tauri app so commands hit the real Rust engine.",
  );
}

export async function getAppStatus(): Promise<AppStatus> {
  if (!isTauriRuntime()) return PREVIEW_STATUS;
  return invoke<AppStatus>("app_status");
}

export async function listPairs(): Promise<PairInfo[]> {
  if (!isTauriRuntime()) return PREVIEW_PAIRS;
  return invoke<PairInfo[]>("list_pairs");
}

export async function runLocalDemo(pair: string, path: SwapPath): Promise<SwapReport> {
  if (!isTauriRuntime()) previewOnly();
  return invoke<SwapReport>("run_local_demo", { pair, path });
}

export async function runP2pDemo(
  pair: string,
  path: SwapPath,
  baseAmount: number,
  quoteAmount: number,
): Promise<SwapReport> {
  if (!isTauriRuntime()) previewOnly();
  return invoke<SwapReport>("run_p2p_demo", {
    pair,
    path,
    baseAmount,
    quoteAmount,
  });
}

export async function startMakerListen(
  pair: string,
  path: SwapPath,
  baseAmount: number,
  quoteAmount: number,
): Promise<MakerStatus> {
  if (!isTauriRuntime()) previewOnly();
  return invoke<MakerStatus>("start_maker_listen", {
    pair,
    path,
    baseAmount,
    quoteAmount,
  });
}

export async function getMakerStatus(): Promise<MakerStatus> {
  if (!isTauriRuntime()) {
    return {
      active: false,
      ticket: null,
      pair: null,
      path: null,
      events: [],
      report: null,
      error: "Browser preview has no maker listener.",
    };
  }
  return invoke<MakerStatus>("maker_status");
}

export async function connectTaker(
  ticket: string,
  path: SwapPath,
  baseAmount: number,
  quoteAmount: number,
): Promise<SwapReport> {
  if (!isTauriRuntime()) previewOnly();
  return invoke<SwapReport>("connect_taker", {
    ticket,
    path,
    baseAmount,
    quoteAmount,
  });
}

export async function cancelMaker(): Promise<MakerStatus> {
  if (!isTauriRuntime()) previewOnly();
  return invoke<MakerStatus>("cancel_maker");
}

export async function onSessionEvent(
  handler: (event: SessionEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => undefined;
  return listen<SessionEvent>("session-event", (event) => handler(event.payload));
}

export async function onMakerComplete(handler: () => void): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => undefined;
  return listen("maker-complete", () => handler());
}
