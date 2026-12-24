//! Real 2-peer swap networking over `iroh`.
//!
//! Local tests bind loopback endpoints with relays disabled. iroh 1.7 enables
//! hybrid `X25519MLKEM768` TLS by default.

pub mod endpoint;
pub mod protocol;
pub mod session;
pub mod ticket;

pub use endpoint::{bind_local_endpoint, local_endpoint_addr, TRANSPORT_NOTE};
pub use session::{connect_as_taker, listen_as_maker, run_p2p_demo, P2pDemoKind};
pub use ticket::PeerTicket;
