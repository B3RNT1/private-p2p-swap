# Zovereign Swap — Specification (v0.1)

> [!IMPORTANT]
> **Status & Transparency**
>
> - This repository holds the **Zovereign Swap v0.1 working specification / architecture draft for open review**, plus an **unaudited v0.1 Rust prototype** for local simulation, simnet, and testnet.
> - It is **not production code**. There is no audited swap binary and no security review yet.
> - **Do not use this, or any early build based on it, with mainnet funds.**
> - Drafted by **B3RNT1** (`@B3RNT1` on GitHub, `@KASB3RNT` on X). B3RNT1 is **not a developer**. He used AI tooling to help organize the architecture and specification so that real Rust and cryptography developers can **critique, fork, or build on it in the open**.
> - Corrections, criticism and alternative designs are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md).

## What this is

**Zovereign Swap** is a design proposal for a **zero-fee, non-custodial, peer-to-peer swap app written in Rust**, aimed at letting people trade privacy coins without relying on centralized, KYC exchanges. The first target pair is **KAS↔ZKAS** (transparent Kaspa swapped into shielded ZKAS).

The design is modular: one app shell and one peer-to-peer order book, with pluggable swap engines so other chains can be added later.

Following community discussion in the Zecnero Discord, the Zovereign Swap spec describes a **two-track trading model**:

1. **Track 1 — adaptor-signature atomic swaps** for coin-to-coin trades, starting with KAS↔ZKAS.
2. **Track 2 — optional 2-of-3 FROST shielded escrow (ZIP 312 on RedPallas)** for fiat or manual trades. This track is blocked until a wallet/SDK exposes FROST spend-authorization support.

It also separates **post-quantum hardening that is achievable today** in the app (transport, identity, keystore, release signing) from **on-chain limits** that depend on the underlying chains.

The full details are in **[SPEC.md](SPEC.md)**.

## Core principles

| Principle | Commitment |
|---|---|
| Protocol fees | **Zero.** No protocol cut, no founder fee, no token. |
| Custody | **Non-custodial.** Private keys never leave the user's device. |
| Liquidity | **No liquidity pools.** Peers trade directly through atomic swaps. |
| Matching | **Peer-to-peer order book** with no central matching server. |
| Platforms | **Native Android APK** plus **Linux, macOS and Windows** desktop builds, from **one Rust codebase**. |
| Distribution | **Censorship-resistant:** source and releases mirrored off GitHub (Codeberg, Radicle, IPFS), with published, signed checksums. |
| Scope | Start with KAS↔ZKAS; later BTC, XMR, ZEC, ZMR and other privacy coins, and eventually SOL and ETH. |

## Repository map

| File | Purpose |
|---|---|
| [README.md](README.md) | This overview |
| [SPEC.md](SPEC.md) | White paper & architecture specification (v0.1): principles, modular architecture, two-track model, swap flow, privacy limits, distribution, post-quantum security, roadmap, licensing and security gates, open questions |
| [CONTRIBUTING.md](CONTRIBUTING.md) | How to review, critique, or propose changes |
| [LICENSE-MIT](LICENSE-MIT) | MIT license |
| [LICENSE-APACHE](LICENSE-APACHE) | Apache License 2.0 |
| `crates/zovereign-core` | Shared `SwapEngine` trait, `SwapPair` registry metadata, session state machine, offer format, network guardrails, recovery journal |
| `crates/zovereign-keystore` | Encrypted local keystore (`argon2` + `chacha20poly1305`, `zeroize` on secrets) |
| `crates/zovereign-engine-kas-zkas` | Local/simnet KAS↔ZKAS adaptor-signature engine |
| `crates/zovereign-engines` | Multi-coin adapters for `btc-zkas`, `xmr-zkas`, `zec-zkas`, `zmr-zkas`, and `usdt-zkas` |
| `crates/zovereign-net` | Real 2-peer `iroh` transport with relays disabled for local/CI sessions |
| `crates/zovereign-cli` | CLI for keystores, offers, multi-coin demos, and 2-peer iroh sessions |
| `apps/zovereign-app` | Tauri v2 tester app (desktop + Android) wired to the real Rust engines |

## Running the v0.1 prototype

This prototype is **local-simulation / simnet / testnet only**. It refuses mainnet network names and mainnet address prefixes for every supported pair (`kaspa:` / `zkas:`, Bitcoin `bc1` / `1` / `3`, Monero `4` / `8`, Zcash `u1` / `zs1` / `t1`, Zecnero `nu1` / `N1` / `N3`, USDT `usdt:` / bare Ethereum `0x` / Tron `T…`). It is unaudited. **Never use it with mainnet funds.**

The KAS↔ZKAS engine follows the Track 1 adaptor-signature flow described in [SPEC.md](SPEC.md) and aligned with FundingKaspa's [RKKasZkasSwap](https://github.com/LiveLaughLove13/RKKasZkasSwap) protocol steps. v0.1 does **not** vendor that workspace: upstream pins Kaspa consensus git crates and Halo 2 proving, which would make a standalone CI build brittle. Live RPC/VM execution is documented as a follow-up in `crates/zovereign-engine-kas-zkas/src/live_boundary.rs`.

The additional pairs are honest local/simnet protocol simulations behind the same `SwapEngine` boundary:
- `btc-zkas`: Taproot/Schnorr adaptor simulation; live Bitcoin RPC is not wired.
- `xmr-zkas`: Ed25519 cross-curve adaptor simulation; live Monero RPC is not wired.
- `zec-zkas`: transparent-leg adaptor simulation plus a ZKAS note; live Zcash RPC is not wired.
- `zmr-zkas`: coordinated Orchard 2-of-2 simulation. [SPEC.md](SPEC.md) notes that a direct ZMR↔ZKAS swap cannot use script timelocks; this adapter does not claim live trustless settlement.
- `usdt-zkas`: adaptor-compatible ERC-20 HTLC simulation plus a ZKAS note; live Ethereum/Sepolia RPC and ERC-20 HTLC contract deployment are not wired.

Peer transport uses `iroh` 1.7 with the default hybrid `X25519MLKEM768` TLS key exchange. Local demos and CI disable relays and dial `127.0.0.1` directly.

Requirements: a current stable Rust toolchain.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Encrypted keystore (password comes from the environment; raw private keys are not accepted as CLI arguments):

```bash
export ZOVEREIGN_KEYSTORE_PASSWORD='choose-a-local-demo-password'
cargo run -p zovereign-cli -- keystore init --path data/wallet.keystore.json --label demo --role maker
cargo run -p zovereign-cli -- keystore info --path data/wallet.keystore.json
```

Offers:

```bash
cargo run -p zovereign-cli -- offer create \
  --pair kas-zkas \
  --network local_sim \
  --maker-kas-address kaspasim:aabbccdd \
  --maker-zkas-address zkassim:11223344 \
  --out data/offer.json
cargo run -p zovereign-cli -- offer inspect --input data/offer.json
```

Supported pairs and guardrails:

```bash
cargo run -p zovereign-cli -- demo pairs
cargo run -p zovereign-cli -- pairs list
```

Local 2-peer demos (no central server):

```bash
cargo run -p zovereign-cli -- demo happy --pair kas-zkas
cargo run -p zovereign-cli -- demo happy --pair btc-zkas
cargo run -p zovereign-cli -- demo refund-maker --pair xmr-zkas
cargo run -p zovereign-cli -- demo refund-taker --pair zec-zkas
cargo run -p zovereign-cli -- demo happy --pair zmr-zkas
cargo run -p zovereign-cli -- demo happy --pair usdt-zkas
```

- `demo happy` settles a maker↔taker swap using encrypted keystores and a pre-lock recovery journal.
- `demo refund-maker` shows the timeout path when the maker stalls after both legs are locked.
- `demo refund-taker` shows the timeout path when the taker stalls after the ZKAS lock.
- `--pair` defaults to `kas-zkas` and also accepts `btc-zkas`, `xmr-zkas`, `zec-zkas`, `zmr-zkas`, and `usdt-zkas`.

Live local 2-peer `iroh` session (loopback, no external relay):

```bash
cargo run -p zovereign-cli -- demo p2p --pair kas-zkas
cargo run -p zovereign-cli -- demo p2p --pair btc-zkas --path abort
cargo run -p zovereign-cli -- demo p2p --pair usdt-zkas
```

## Running the Tauri tester app

The desktop/Android app is a tester shell around the same unaudited local/simnet engines. It does **not** add live mainnet or RPC execution. The home screen stays in **Test Mode (Simnet)** and mainnet is refused.

The Tauri crate lives outside the default Cargo workspace so headless `cargo test --workspace` CI does not need WebKit/GTK.

### Desktop (local)

Linux needs the [Tauri v2 system packages](https://v2.tauri.app/start/prerequisites/) (`libwebkit2gtk-4.1-dev` and friends). Then:

```bash
cd apps/zovereign-app
npm install
npm run tauri dev
```

Release desktop bundle:

```bash
cd apps/zovereign-app
npm install
npm run tauri build
```

Inside the app, everyday testers see three simple screens:

- **Swap** — pick a coin, enter amounts, tap **Swap Now**. Live USD prices are fetched from public feeds and cached locally; if a coin has no live quote, the pair stays on a **Manual / Cached** rate you can edit.
- **P2P** — **Create Offer** (QR + Copy Code) or **Join Offer**
- **More** — supported pairs, local practice vs two-device testing, cancel/refund, and the raw journal

The same real engines still run under the hood: local simnet paths, in-process 2-peer `iroh` sessions, and a two-device offer/join flow on a shared reachable LAN (relays stay disabled).

### Android APK (local)

Install the Android SDK, NDK, JDK 17, and Rust Android targets, then:

```bash
cd apps/zovereign-app
npm install
npm run tauri android init
node scripts/ensure-android-permissions.mjs
npm run tauri android build -- --apk --target aarch64
```

The aarch64 APK is written under `apps/zovereign-app/src-tauri/gen/android/app/build/outputs/apk/`. Sideload it for testing only. It is not a Play Store build and it still refuses mainnet. CI signs that release APK with a debug key so it stays installable and small.

### Download CI builds

GitHub Actions workflow [`.github/workflows/app-build.yml`](.github/workflows/app-build.yml) runs on pull requests, pushes to `main`, tags, and `workflow_dispatch`. After a run finishes, open the workflow summary and download:

- `zovereign-swap-linux-desktop` — Linux `.deb` / AppImage
- `zovereign-swap-android-apk` — installable aarch64 `.apk` for sideloading

The default Rust CI job stays headless and does not compile the Tauri crate.

Manual 2-peer commands:

```bash
cargo run -p zovereign-cli -- peer listen --pair kas-zkas
# copy the printed ticket, then in another terminal:
cargo run -p zovereign-cli -- peer connect --ticket zovticket...
```

## Source repository

Zovereign Swap is currently published at <https://github.com/B3RNT1/private-p2p-swap>.

```
git clone https://github.com/B3RNT1/private-p2p-swap.git
```

## Licensing and upstream code

This repository is dual-licensed under **MIT OR Apache-2.0**, at your option.

The upstream prototype [LiveLaughLove13/RKKasZkasSwap](https://github.com/LiveLaughLove13/RKKasZkasSwap) by FundingKaspa is dual-licensed under **MIT OR Apache-2.0** (commit [`6657178`](https://github.com/LiveLaughLove13/RKKasZkasSwap/commit/6657178), Dec 21, 2026), matching this repository. The v0.1 engine is an original local/simnet implementation aligned with that prototype's publicly documented protocol. No RKKasZkasSwap crates are vendored here.

## Security note

The upstream prototype's mainnet CLI takes raw private keys and seeds as command-line arguments. No real mainnet keys should be used with it or with any early build until an audited encrypted local keystore and an independent cryptographic review exist.

This repository's v0.1 prototype stores keys in an encrypted local keystore and refuses mainnet, but it remains unaudited simulation code. **Do not use it with mainnet funds.**
