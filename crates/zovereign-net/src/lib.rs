//! Real 2-peer swap networking over `iroh`.
//!
//! Local tests bind loopback endpoints with relays disabled. iroh 1.7 enables
//! hybrid `X25519MLKEM768` TLS by default. The GUI can bind LAN addresses so a
//! second device can dial a `zovticket...` on the same reachable network.

pub mod endpoint;
pub mod protocol;
pub mod session;
pub mod ticket;

pub use endpoint::{
    bind_endpoint, bind_local_endpoint, endpoint_addr, local_endpoint_addr, BindMode,
    APP_TRANSPORT_NOTE, TRANSPORT_NOTE,
};
pub use session::{
    connect_as_taker, connect_as_taker_with, listen_as_maker, listen_as_maker_with, run_p2p_demo,
    run_p2p_demo_with, P2pDemoKind, SessionEvent, SessionHooks, SwapAmounts, DEFAULT_BASE_AMOUNT,
    DEFAULT_QUOTE_AMOUNT,
};
pub use ticket::PeerTicket;
