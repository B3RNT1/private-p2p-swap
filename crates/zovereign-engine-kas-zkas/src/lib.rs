//! Local/simnet KAS↔ZKAS adaptor-signature engine.
//!
//! This crate implements [`zovereign_core::SwapEngine`] for the first trading pair.
//! Execution is confined to [`zovereign_core::Network::LocalSim`], testnet, and
//! simnet. Live RKKasZkasSwap RPC/VM integration is documented in [`live_boundary`].

pub mod adaptor;
pub mod demo;
pub mod engine;
pub mod ledger;
pub mod live_boundary;
pub mod pallas_lock;
pub mod scalar;

pub use demo::{run_local_demo, DemoKind, DemoReport};
pub use engine::{KasZkasEngine, PublicSetup, SwapBoard};
pub use ledger::LocalSimLedger;
pub use live_boundary::{INTEGRATION_NOTE, LIVE_RPC_ENABLED};
