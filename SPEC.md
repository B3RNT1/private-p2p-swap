# Zovereign Swap — White Paper & Architecture Specification (v0.1)

> **Status: Zovereign Swap v0.1 working specification / architecture draft for open review.**
> This is not production code. There is no working app, audited swap binary, or security review yet. **Do not use this, or any early build based on it, with mainnet funds.**
>
> Drafted by B3RNT1 (`@B3RNT1` on GitHub, `@KASB3RNT` on X). B3RNT1 is not a developer. He used AI tooling to help organize this architecture and specification so that real Rust and cryptography developers can critique, fork, or build on it in the open.
>
> Draft date: Dec 20, 2026.

## Contents

1. [Summary](#1-summary)
2. [Problem and principles](#2-problem-and-principles)
3. [Modular architecture](#3-modular-architecture)
4. [Two-track trading model](#4-two-track-trading-model)
5. [How KAS↔ZKAS swaps work (Track 1)](#5-how-kaszkas-swaps-work-track-1)
6. [Privacy model and limits](#6-privacy-model-and-limits)
7. [Distribution and censorship resistance](#7-distribution-and-censorship-resistance)
8. [Post-quantum (PQ) security](#8-post-quantum-pq-security)
9. [Phased roadmap](#9-phased-roadmap)
10. [Dependencies, licensing and security gates](#10-dependencies-licensing-and-security-gates)
11. [Open questions for reviewers](#11-open-questions-for-reviewers)
12. [References and acknowledgements](#12-references-and-acknowledgements)

---

## 1. Summary

This document describes **Zovereign Swap**, a proposed **zero-fee, non-custodial, peer-to-peer swap app**, written in Rust, that lets people trade privacy coins without going through a centralized, KYC exchange. The first target pair is **KAS↔ZKAS**: transparent Kaspa (KAS) swapped into shielded ZKAS.

The design is modular. One cross-platform app shell and one peer-to-peer order book sit on top of pluggable swap engines, so other chains (BTC, XMR, ZEC, ZMR and other privacy coins, and later SOL and ETH) can be added without rewriting the app.

Since the first draft, community feedback in the Zecnero Discord has shaped a **two-track trading model**:

- **Track 1 — adaptor-signature atomic swaps** for coin-to-coin trades (starting with KAS↔ZKAS).
- **Track 2 — 2-of-3 FROST shielded escrow (ZIP 312 on RedPallas)** for fiat or manual trades, which depends on wallet/SDK support that does not exist yet.

This is a design document. Nothing in it has been implemented or reviewed yet.

## 2. Problem and principles

Privacy coins lose their core value when users have to buy or sell them on centralized KYC exchanges. Thin centralized order books create wide spreads, single points of failure, custody risk, and identity trails that defeat on-chain privacy.

ZKAS has no smart contracts, which initially looked like a blocker for a decentralized exchange. Adaptor-signature atomic swaps remove that blocker without needing consensus changes or pooled capital. Instead of funding liquidity pools, peers match directly through a decentralized order book and settle trustlessly on-chain.

| Principle | Commitment |
|---|---|
| Protocol fee | 0% (no protocol cut, no founder fee, no token) |
| Custody model | Non-custodial; private keys never leave the user's device |
| Capital model | Peer-to-peer order book over atomic swaps; no pooled liquidity required |
| First pair | KAS ↔ ZKAS (transparent KAS into shielded ZKAS) |
| Target platforms | Android (APK), Linux, macOS, and Windows from one Rust core |
| Long-term scope | Modular swap engines for BTC, XMR, ZEC, ZMR, SOL, ETH, and other privacy coins |

## 3. Modular architecture

One cross-platform shell and P2P order book sit above pluggable swap engines so new chains can be added without rewriting the app.

```text
  ┌─────────────────────────────────────────────┐
  │ Cross-platform app shell                    │
  │ Android APK · Linux · macOS · Windows       │
  │ (local signing, encrypted local keystore)   │
  └───────────────┬───────────────┬─────────────┘
     post / match │               │ start / monitor swap
                  ▼               ▼
  ┌───────────────────────┐  ┌───────────────────────────┐
  │ P2P order book &      │─▶│ Swap coordinator &        │
  │ discovery             │  │ watchtower                │
  │ (no central server)   │  │ state machine, timeouts,  │
  └───────────────────────┘  │ refund safety             │
                             └──────┬───────┬───────┬────┘
                                    │       │       │
                 Track 1 (Phase 1)  │       │       │  future adapters
                                    ▼       ▼       ▼
                   ┌───────────┐ ┌───────────┐ ┌──────────────┐ ┌──────────────┐
                   │ KAS↔ZKAS  │ │ 2-of-3    │ │ UTXO/privacy │ │ Smart-       │
                   │ adaptor   │ │ FROST     │ │ adapters     │ │ contract     │
                   │ engine    │ │ escrow    │ │ BTC, XMR,    │ │ adapters     │
                   │           │ │ (Track 2) │ │ ZEC, ZMR     │ │ SOL, ETH     │
                   └───────────┘ └───────────┘ └──────────────┘ └──────────────┘
                      all engines implement a shared `SwapEngine` interface
```

Separating the user interface and order discovery from chain-specific swap logic keeps the first release small and testable on KAS↔ZKAS while making room for UTXO, privacy, and smart-contract chains later. Each chain family implements a shared swap interface (`SwapEngine`) for locking funds, verifying counterparty state, claiming, and broadcasting refunds on timeout.

The sketch below is illustrative only. It is not a committed API.

```rust
/// Illustrative sketch of the shared engine boundary. Subject to redesign by reviewers.
pub trait SwapEngine {
    type Offer;
    type Session;

    fn prepare(&self, offer: &Self::Offer) -> Result<Self::Session, SwapError>;
    fn lock(&self, session: &mut Self::Session) -> Result<LockReceipt, SwapError>;
    fn verify_counterparty(&self, session: &Self::Session) -> Result<(), SwapError>;
    fn claim(&self, session: &mut Self::Session) -> Result<ClaimReceipt, SwapError>;
    fn refund(&self, session: &mut Self::Session) -> Result<RefundReceipt, SwapError>;
}
```

## 4. Two-track trading model

Community member `tamby_` proposed in the Zecnero Discord that a decentralized P2P market for Orchard-based privacy coins could combine two mechanisms. The Zovereign Swap spec adopts that idea as two tracks that share the same app shell, order book and keystore.

| | Track 1: Adaptor-signature atomic swaps | Track 2: 2-of-3 FROST shielded escrow |
|---|---|---|
| Trade type | Coin-to-coin (e.g. KAS↔ZKAS) | Fiat or manual trades (e.g. ZMR, ZEC or ZKAS for fiat or off-chain payment) |
| Trust model | Trustless: either both legs settle or both refund | Non-custodial, but needs an arbitrator for disputes |
| Parties | Two peers | Buyer, seller, arbitrator (any 2 of 3 can spend) |
| Status | Prototype reference exists (MIT OR Apache-2.0, unaudited) | Blocked on wallet/SDK FROST support |

### 4.1 Track 1 — Adaptor-signature atomic swaps (coin-to-coin)

- Starts with **KAS↔ZKAS**: transparent Kaspa swapped into shielded ZKAS.
- Inspired by FundingKaspa's **RKKasZkasSwap** prototype, which demonstrates a one-to-one, scriptless, cross-curve KAS↔ZKAS atomic swap with no consensus changes on either network. See [Section 10](#10-dependencies-licensing-and-security-gates) for its licensing status.
- Lives behind the modular `SwapEngine` interface, so BTC, XMR, ZEC, ZMR and other privacy coins can plug in later as separate engine modules.
- `tamby_` noted that this adaptor-signature construction requires **one leg with script timelocks** (for example Kaspa or Bitcoin). Both ZKAS and ZMR are Orchard-only, so a **direct `ZMR↔ZKAS` swap cannot use this construction**.
- The direct port `tamby_` outlined is **KAS↔ZMR**: swap `zakura-orchard` for Zecnero's orchard crate and swap the ZKAS gRPC client for `zecnerod`'s RPC, keeping Kaspa as the script-timelock leg. **BTC↔ZMR** and **BTC↔ZKAS** are the next step, using Bitcoin for the timelock. Both reuse the flow in [Section 5](#5-how-kaszkas-swaps-work-track-1).
- `tamby_` also noted that, longer term, **adaptor signatures on RedPallas** could allow trustless atomic swaps such as ZMR↔XMR or ZMR↔BTC, similar to existing XMR↔BTC swaps. This is described as harder research and is an open question here.

### 4.2 Track 2 — 2-of-3 FROST shielded escrow (ZIP 312 on RedPallas) for fiat / manual trades

- **Optional** non-custodial 2-of-3 escrow between **buyer, seller and arbitrator**.
- FROST threshold signatures work with RedPallas, the signature scheme used by Orchard (see ZIP 312 and the Zcash Foundation's `frost`/`reddsa` libraries). A 2-of-3 arrangement means no single party, including the arbitrator, can move the funds alone, and any two parties can release or refund them.
- Funds stay **shielded** on Orchard-based chains (ZEC, ZMR, ZKAS) while in escrow.
- **Optional encrypted-memo offer transport:** `tamby_` suggested that the order book and offers could travel in encrypted memos, so the whole market could stay inside the chain. This is an idea to evaluate, not a decision. It raises questions about cost, spam, metadata leakage and wallet support.
- Disputes: if buyer and seller disagree (for example, over whether a fiat payment arrived), the arbitrator co-signs with one of them. The arbitrator selection, reputation and incentives are **not designed yet**.
- **Arbitrator privacy:** in 2-of-3 FROST shielded escrow, the arbitrator learns trade metadata (and any off-chain/fiat details shared during a dispute).

**2-of-2 joint notes already work without FROST.** RKKasZkasSwap already spends a joint Orchard note with a 2-of-2 key split (`zakura-reddsa` 2-of-2 `SpendAuth`): each swap party holds one share, and both shares are required to spend. That is the shielded note Track 1 uses. The script-timelock leg and the pre-signed refund in [Section 5](#5-how-kaszkas-swaps-work-track-1) cover a missing counterparty. This 2-of-2 split works without ZIP 312.

**Prerequisite (blocking) for Track 2.** As `tamby_` pointed out, **2-of-3 arbitrated escrow** still requires **FROST (ZIP 312) spend-authorization** support in the wallet/SDK, so an arbitrator can hold a third share and any two of the three parties can spend. According to that discussion, Zecnero's library currently supports only **transparent P2SH multisig**. Track 2 is therefore a design proposal that waits on the wallet/SDK teams' decision; it is not scheduled work.

## 5. How KAS↔ZKAS swaps work (Track 1)

Based on the one-to-one adaptor-signature flow demonstrated in RKKasZkasSwap. ZKAS is an Orchard-only chain: it has **no transparent pool**, and Orchard has **no script-enforced timelock opcodes** such as `OP_CLTV`. A ZKAS lock is therefore a shielded note controlled by the swap protocol, not a script-locked output with an on-chain timeout. Settlement on the ZKAS side is a claim into a shielded address.

| Step | From → To | Action |
|---|---|---|
| 1 | ZKAS holder → P2P order book | Posts a fixed-size or limit ZKAS/KAS offer |
| 2 | KAS holder → P2P order book | Matches the offer and connects peer-to-peer |
| | | *No custodian, no liquidity pool, no ZKAS smart contracts required* |
| 3 | KAS holder → ZKAS holder | Exchanges adaptor-signature setup and staggered timelock refund parameters (`T_KAS` vs `T_ZKAS`) |
| 4 | ZKAS holder → KAS holder | Locks ZKAS in a shielded swap note and pre-signs a timelocked refund transaction for that note |
| 5 | KAS holder → ZKAS holder | Locks KAS into an adaptor-locked output |
| 6 | ZKAS holder → KAS holder | Claims KAS, revealing the secret scalar on-chain |
| 7 | KAS holder | Extracts the secret and claims ZKAS into a shielded address |

Refunds are **not** executed automatically on-chain. If either side disappears mid-swap, the wallet or a watchtower must **broadcast a pre-signed timelocked refund transaction** after the relevant timeout. On an Orchard-only chain this broadcast is required because there is no script opcode that returns the funds by itself. The KAS leg may still use Kaspa script timelocks; the ZKAS leg cannot.

`tamby_` pointed out what that split implies for other pairs. This construction needs **one leg with script timelocks**. Kaspa provides that leg for KAS↔ZKAS. ZMR, like ZKAS, is Orchard-only, so a **direct `ZMR↔ZKAS` swap cannot use this construction**: neither side can enforce a script timeout. The same flow ports directly to **KAS↔ZMR** by swapping `zakura-orchard` for Zecnero's orchard crate and swapping the ZKAS gRPC client for `zecnerod`'s RPC. **BTC↔ZMR** and **BTC↔ZKAS** follow, with Bitcoin supplying the timelock. See [Section 4.1](#41-track-1--adaptor-signature-atomic-swaps-coin-to-coin).

**Staggered timelocks** (`T_KAS` vs `T_ZKAS`) are required so the two legs expire at different times. Without that stagger, a late claim on one chain can race a refund on the other and enable a double-claim.

Because swaps settle peer-to-peer, nobody needs to seed or custody a liquidity pool, and the app takes zero fees beyond normal network transaction fees.

## 6. Privacy model and limits

Because the KAS side of a swap settles on a public ledger, an outside observer can estimate the ZKAS amount from the KAS amount and market price. This design does not pretend that link disappears; instead, it narrows what leaks and plans layered mitigations.

| Mechanism | What it does | Status |
|---|---|---|
| Transparent-to-shielded settlement | KAS enters on a public chain; ZKAS settles into a shielded address rather than sitting transparent. | Included in Phase 1 design |
| Fixed swap denominations | Standardized trade sizes reduce exact-amount correlation between the public KAS leg and the ZKAS leg. | Planned in order book (Phase 2) |
| Batched settlement | Grouping multiple swaps into shared settlement windows blurs individual input-to-output links. | Research / Phase 2–3 |
| Shielded pool reserves | Would hide liquidity depth and amounts completely, but likely requires ZKAS scripting support. | Open question for ZKAS devs |

Network-level privacy (for example, hiding IP addresses of peers) is not addressed in this draft and is an open question. If `iroh` is used for peer transport, it uses public relays by default for NAT traversal, which exposes IP and connection metadata to those relays unless self-hosted relays or Tor/mixnet transport are used.

In Track 2, the 2-of-3 FROST arbitrator learns trade metadata and any off-chain or fiat details shared during a dispute.

## 7. Distribution and censorship resistance

A web-only DEX can be taken down at the domain, hosting, or frontend layer. Shipping native binaries for mobile and desktop—and mirroring both source code and release artifacts across independent hosts—means anyone can verify, run, and rebuild the app even if any single platform removes it.

| Platform | Format | Distribution mirrors |
|---|---|---|
| Android | Direct sideloadable APK | GitHub Releases + Codeberg + IPFS |
| Linux | AppImage / static binary | GitHub Releases + Codeberg + IPFS |
| macOS | Signed or reproducible DMG / binary | GitHub Releases + Codeberg + IPFS |
| Windows | Portable EXE / installer | GitHub Releases + Codeberg + IPFS |
| Source code | Git repository + build scripts | GitHub + Codeberg + Radicle (P2P) |

Every release will publish SHA-256 checksums and reproducible build instructions so users do not have to trust a single distributor. Release signing is covered in [Section 8](#8-post-quantum-pq-security).

## 8. Post-quantum (PQ) security

B3RNT1 asked whether the app itself could be made post-quantum. The honest answer is: **partly, today, and only off-chain**. This section separates what can be built now in the app from what depends on the underlying chains.

### 8.1 App, transport, keystore and distribution layer (achievable today)

These are candidate components, not decisions. All are proposed with Android build ergonomics in mind, preferring pure-Rust implementations to avoid C/NDK friction.

| Layer | Candidate approach | Notes |
|---|---|---|
| Peer transport | `iroh` hybrid ML-KEM transport (hybrid `X25519MLKEM768` key exchange, with ML-KEM implemented in pure Rust), **or** `x25519-dalek` + `libcrux-ml-kem` (ARM64 NEON support) for a custom channel | Protects peer traffic against "harvest now, decrypt later" if the hybrid is used correctly. `iroh` is also a candidate for P2P discovery. Relay metadata exposure is covered in [Section 6](#6-privacy-model-and-limits). |
| Peer identity and orders | Hybrid Ed25519 + `ml-dsa` (FIPS 204), or `slh-dsa` (FIPS 205) | A signature should be accepted only if **both** the classical and PQ signatures verify. To limit bandwidth, ML-DSA public keys (large) would be shared once per peer identity rather than attached to every order; orders would carry only signatures and a key reference. |
| Local encrypted keystore | `argon2` (password-based key derivation) + `chacha20poly1305` or `aes-gcm` with 256-bit keys | Symmetric crypto with 256-bit keys is widely considered to retain a large security margin against Grover's algorithm. Android Keystore integration is an open question. |
| Release signing | `minisign` with SLH-DSA (pure Rust; supports post-quantum SLH-DSA signatures plus Ed25519) | Signs APK and desktop releases alongside SHA-256 checksums. Consider publishing both SLH-DSA and Ed25519 signatures for compatibility. |
| Android builds | `cargo-ndk` for Android NDK builds | Builds the Rust core for Android ABIs. |

Hybrid key exchange and hybrid signatures protect the **app's communication and releases**. They do **not** make funds on-chain post-quantum.

### 8.2 On-chain layer (current limits)

- **Kaspa** authorizes spends with Schnorr signatures, which a cryptographically relevant quantum computer could break. Draft **KIP-22** hides public keys behind a hash until the output is spent, which protects idle outputs from key recovery but does not protect a key once it is revealed at spend time. It is not a post-quantum signature scheme.
- **Orchard / Halo 2 chains (ZKAS, ZEC, ZMR)** use RedPallas signatures and are not post-quantum at the consensus layer today. PQ migration is a roadmap topic for these ecosystems, not something this app can add.
- If ZKAS ever migrates off RedPallas/Orchard to a hash-only post-quantum scheme (such as its Dec 2026 Obsidian whitepaper preprint, which has no public code yet), both Track 1 (RedPallas adaptor signatures) and Track 2 (ZIP 312 FROST) would require a new `SwapEngine` implementation.
- **RKKasZkasSwap** includes early PQ-oriented hooks: `pq_hash_commitment` (BLAKE2b-256 secret commitments), a KIP-22 hidden-pubkey envelope, an algorithm-agnostic compiler in `auth_scheme.rs` that models future PQ signature methods (e.g. SLH-DSA, ML-DSA) behind a hash-preimage witness gate, and KIP-22 script envelopes. These are best read as **forward-looking design scaffolding**: they prepare the swap scripts for a future PQ upgrade, but they do not make the current swap post-quantum.

In short: the app can be hardened against quantum attacks on its transport, identity, storage and releases today. On-chain funds remain only as quantum-resistant as the chains they live on.

## 9. Phased roadmap

| Phase | Item | Detail | Notes |
|---|---|---|---|
| Phase 0 | License clearance and repo setup | Upstream RKKasZkasSwap is dual-licensed under MIT OR Apache-2.0 (commit `6657178`, Dec 21, 2026). The public repository is set up; automated CI builds remain to be added. | **License clearance done** (`6657178`, Dec 21, 2026). CI still open. |
| Phase 0 | Safety hardening of the swap CLI | Replace raw private-key CLI inputs with encrypted local key storage, add testnet-only guardrails, and document end-to-end swap and refund failure paths. | Required before any mainnet user testing |
| Phase 1 | Modular Rust core and wallet wrapper | Separate the KAS↔ZKAS adaptor-signature engine behind a generic `SwapEngine` trait so future chains plug in cleanly, and wrap it with local wallet and watchtower refund monitoring. | One Rust codebase targeting mobile and desktop |
| Phase 1 | Native app MVP (APK + desktop) | Ship direct downloads for Android (APK), Linux, macOS, and Windows supporting one-to-one KAS↔ZKAS atomic swaps with transparent-to-shielded settlement. | Testnet first, then small-value mainnet beta |
| Phase 2 | Peer-to-peer order book and privacy upgrades | Add decentralized order discovery (no central matching server), fixed swap denominations to reduce amount correlation, and mirror all source and binaries to Codeberg, Radicle, and IPFS. | Replaces manual peer-to-peer matching |
| Phase 3 | Privacy and UTXO swap adapters | Add pluggable atomic-swap modules for BTC, Monero (XMR), Zcash (ZEC), Zecnero (ZMR), and additional community privacy coins using the same order book and wallet shell. | Each chain ships as an independent engine module |
| Phase 3+ (optional) | Track 2: 2-of-3 FROST shielded escrow | Fiat / manual trades using 2-of-3 FROST (ZIP 312) escrow on Orchard-based chains. | **Blocked:** requires FROST spend-authorization support in the wallet/SDK |
| Phase 4 | Smart-contract chain adapters (SOL, ETH) | Integrate HTLC or escrow-based swap adapters for Solana and Ethereum so users can move between high-liquidity ecosystems and privacy coins without KYC exchanges. | Zero protocol fees; users pay only native network gas |

No dates are committed. Progress depends on licensing, review, and volunteer developer interest.

## 10. Dependencies, licensing and security gates

### 10.1 Upstream prototype licensing

- `https://github.com/LiveLaughLove13/RKKasZkasSwap` is dual-licensed under **MIT OR Apache-2.0** as of Dec 21, 2026 (commit `6657178`, <https://github.com/LiveLaughLove13/RKKasZkasSwap/commit/6657178>), compatible with this repository's dual license.
- **No code from RKKasZkasSwap is copied, vendored or forked in this repository yet**. This repository contains only specification text. It refers to the prototype by name and describes its publicly documented ideas.
- The matching dual license clears the earlier reuse blocker. Any later code reuse still has to satisfy the security gates in Section 10.2. The alternative remains a clean-room implementation written from a specification without copying upstream code.

### 10.2 Security gates

On Dec 21, 2026, `LiveLaughLove13/RKKasZkasSwap` landed protocol safety fixes from ZKAS dev Ronnie's review in commit `ebca4bb` (<https://github.com/LiveLaughLove13/RKKasZkasSwap/commit/ebca4bb>): holding Alice's `tx_buy` adaptor until the ZKAS escrow confirms, persisting escrow spend secrets with recovery, paying the real Orchard address, and requiring key-share signatures on both curves against `xG + tH` unspendable-note attacks. The gates below remain requirements.

- **Raw-key prototype gate:** the upstream prototype's mainnet CLI accepts raw private keys and seeds as hex command-line arguments. **No real mainnet keys** should be used with it or with any early build until an audited encrypted local keystore exists and an independent cryptographic review has been done.
- **Testnet first:** any implementation should be exercised on testnet, including refund and timeout failure paths, before any mainnet use.
- **Watchtower:** offline mobile users need a defined way to stay protected if a counterparty stalls and a timelock refund must be broadcast.
- **Independent review:** funds-handling code should receive open, independent review before it is recommended to anyone.

### 10.3 This repository's license

This Zovereign Swap specification is dual-licensed under [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE), at your option. The source repository is <https://github.com/B3RNT1/private-p2p-swap>.

## 11. Open questions for reviewers

- [ ] **FROST ZIP 312 spend-auth API surface:** what would a wallet/SDK need to expose (key generation / DKG, nonce commitments, signature shares, aggregation) for a community developer to build 2-of-3 shielded escrow safely?
- [ ] **RedPallas adaptor signatures feasibility:** are adaptor signatures practical on RedPallas for trustless swaps between Orchard-based chains and BTC or XMR? What are the main obstacles?
- [ ] **Cross-curve adaptor design:** is the KAS (secp256k1 Schnorr) ↔ ZKAS (Orchard) adaptor and DLEQ construction sound as prototyped? What assumptions need checking?
- [ ] **P2P order book spam/Sybil resistance:** how should a server-less order book resist spam, fake orders and Sybil peers without KYC or fees? Which transport (e.g. `iroh`, libp2p, Nostr relays, Tor-friendly gossip)?
- [ ] **Price discovery and order-book spoofing:** when a privacy coin has no CEX listing, price discovery comes from live P2P bids/asks anchored to the liquid counterparty leg (e.g. KAS or BTC). How should a zero-fee, no-KYC P2P order book deter fake/spoofed quotes while keeping settled fills private?
- [ ] **Encrypted-memo offers:** are encrypted memos a practical transport for offers, and what do they leak?
- [ ] **Watchtower design:** how do mobile users get refunds broadcast if they are offline near a timeout?
- [ ] **Android keystore/NDK build ergonomics:** which keystore design and PQ libraries build cleanly for Android with `cargo-ndk`, and how should the Android Keystore / StrongBox be used?
- [ ] **PQ choices:** hybrid Ed25519 + ML-DSA vs. SLH-DSA for identity; is sharing ML-DSA keys once per peer a sound approach?
- [ ] **Arbitrator model for Track 2:** how are arbitrators chosen, and what stops collusion?
- [ ] **ZKAS scripting:** is shielded-reserve scripting feasible long term, or do batched atomic swaps remain the path?
- [x] **Licensing of upstream prototype:** RKKasZkasSwap is dual-licensed under MIT OR Apache-2.0 as of Dec 21, 2026 (commit `6657178`).

From the earlier draft (status as of Dec 17, 2026), still open: key safety, watchtower design, P2P order-book transport selection, and the ZKAS scripting check.

## 12. References and acknowledgements

- RKKasZkasSwap — Rust KAS↔ZKAS atomic swap prototype by FundingKaspa: <https://github.com/LiveLaughLove13/RKKasZkasSwap>
- ZKAS project: <https://zkas.info>
- ZIP 312 — FROST for Spend Authorization Multisignatures (Zcash): <https://zips.z.cash/zip-0312>
- `iroh`: <https://github.com/n0-computer/iroh>
- `minisign` (Rust): <https://github.com/jedisct1/rust-minisign>
- NIST FIPS 203 (ML-KEM), FIPS 204 (ML-DSA), FIPS 205 (SLH-DSA)

Thanks to `tamby_` in the Zecnero Discord for the two-track idea (2-of-3 FROST shielded escrow plus adaptor-signature atomic swaps) and for pushing for open review, and to FundingKaspa for publishing the KAS↔ZKAS swap prototype.
