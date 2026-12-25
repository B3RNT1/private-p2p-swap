//! Live RPC / node integration boundary for the multi-coin adapters.
//!
//! Every adapter in this crate is a local/simnet protocol simulation. None of
//! them talk to Bitcoin Core, monerod, zcashd/zebrad, zecnerod, Ethereum/Sepolia
//! RPC, Kaspa wRPC, or ZKAS gRPC. That keeps CI self-contained and prevents
//! accidental mainnet use.

/// Marker documenting that live chain RPC is disabled.
pub const LIVE_RPC_ENABLED: bool = false;

/// Human-readable integration note for CLI `--help` and docs.
pub const INTEGRATION_NOTE: &str = "v0.1 multi-coin adapters are local/simnet protocol simulations. Live BTC/XMR/ZEC/ZMR/USDT/KAS/ZKAS RPC integration is a documented follow-up; mainnet is refused.";
