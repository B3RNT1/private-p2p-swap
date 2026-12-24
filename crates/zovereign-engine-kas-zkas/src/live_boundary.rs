//! Integration boundary for live `RKKasZkasSwap` RPC / VM execution.
//!
//! This crate currently ships a **local/simnet** adaptor-signature engine so the
//! workspace builds quickly and `cargo test` passes without Kaspa consensus
//! crates, Halo 2 proving, or ZKAS gRPC.
//!
//! A later live adapter should keep the same [`zovereign_core::SwapEngine`]
//! methods and replace the simulated ledger with:
//!
//! | Local simulation step | Live `RKKasZkasSwap` counterpart |
//! |---|---|
//! | [`crate::adaptor`] BIP-340 adaptor encrypt/complete/recover | `cross-curve-dleq` adaptor signatures |
//! | Pallas 2-of-2 share points | `orchard-twoparty` `SharedOrchardLock` + RedPallas SpendAuth |
//! | In-process [`crate::ledger::LocalSimLedger`] | Kaspa wRPC + ZKAS gRPC (`live_rpc.rs`) |
//! | Simulated sighash labels | Real Kaspa `Transaction` + `TxScriptEngine` VM |
//! | Recovery journal in `zovereign-core` | `SwapRecoveryJournal` persisted before `tx_lock` |
//!
//! Protocol alignment with FundingKaspa's RKKasZkasSwap (MIT OR Apache-2.0):
//!
//! 1. ZKAS holder locks a shielded 2-of-2 note and pre-signs a timelocked refund.
//! 2. KAS holder locks KAS only after the ZKAS escrow is confirmed.
//! 3. The KAS `tx_buy` adaptor is released only after that escrow confirmation.
//! 4. ZKAS holder claims KAS, revealing the adaptor secret on the KAS leg.
//! 5. KAS holder extracts the secret and claims ZKAS into a shielded address.
//! 6. If either peer stalls, the remaining peer broadcasts a pre-signed timeout refund.
//!
//! Directly depending on `LiveLaughLove13/RKKasZkasSwap` was not done in v0.1:
//! that workspace pins `edition = 2024`, git `rusty-kaspa` consensus crates, and
//! `zakura-orchard` Halo 2 proving. Those dependencies make a standalone CI
//! build brittle and heavy. The live path remains an explicit follow-up behind
//! this boundary.
//!
//! Upstream: <https://github.com/LiveLaughLove13/RKKasZkasSwap>

/// Marker documenting that v0.1 execution is local simulation only.
pub const LIVE_RPC_ENABLED: bool = false;

/// Human-readable integration note for CLI `--help` and docs.
pub const INTEGRATION_NOTE: &str = "v0.1 uses a local/simnet adaptor engine. Live RKKasZkasSwap RPC/VM execution is a documented follow-up behind zovereign_engine_kas_zkas::live_boundary.";
