//! Local iroh endpoints with relays disabled so CI never needs the public network.

use iroh::{endpoint::presets, Endpoint, RelayMode};
use zovereign_core::{Result, SwapError};

use crate::protocol::ALPN;

/// Bind a loopback iroh endpoint with hybrid PQ TLS (iroh 1.7 default) and no relay.
pub async fn bind_local_endpoint() -> Result<Endpoint> {
    // `Minimal` installs the default rustls provider (ring + hybrid ML-KEM in iroh 1.7).
    // Relays stay disabled so CI dials 127.0.0.1 only.
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .alpns(vec![ALPN.to_vec()])
        .bind_addr("127.0.0.1:0")
        .map_err(|e| SwapError::Other(e.to_string()))?
        .bind()
        .await
        .map_err(|e| SwapError::Other(e.to_string()))
}

/// Direct addressing information for a bound local endpoint.
pub fn local_endpoint_addr(endpoint: &Endpoint) -> iroh::EndpointAddr {
    let mut addr = iroh::EndpointAddr::new(endpoint.id());
    for socket in endpoint.bound_sockets() {
        addr = addr.with_ip_addr(socket);
    }
    if addr.ip_addrs().next().is_none() {
        endpoint.addr()
    } else {
        addr
    }
}

pub const TRANSPORT_NOTE: &str = "iroh 1.7 QUIC with default hybrid X25519MLKEM768 TLS; local tests disable relays and dial 127.0.0.1 directly";
