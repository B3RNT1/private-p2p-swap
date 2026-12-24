//! Local iroh endpoints with relays disabled so CI never needs the public network.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use iroh::{endpoint::presets, Endpoint, RelayMode};
use zovereign_core::{Result, SwapError};

use crate::protocol::ALPN;

/// How a peer endpoint is bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindMode {
    /// Loopback only. Used by CLI demos and CI.
    Loopback,
    /// All interfaces, advertising LAN addresses so another device can dial in.
    Lan,
}

/// Bind a loopback iroh endpoint with hybrid PQ TLS (iroh 1.7 default) and no relay.
pub async fn bind_local_endpoint() -> Result<Endpoint> {
    bind_endpoint(BindMode::Loopback).await
}

/// Bind an iroh endpoint for the requested mode. Relays stay disabled.
pub async fn bind_endpoint(mode: BindMode) -> Result<Endpoint> {
    // `Minimal` installs the default rustls provider (ring + hybrid ML-KEM in iroh 1.7).
    // Relays stay disabled so local tests dial direct addresses only.
    let bind_addr = match mode {
        BindMode::Loopback => "127.0.0.1:0",
        BindMode::Lan => "0.0.0.0:0",
    };
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .alpns(vec![ALPN.to_vec()])
        .bind_addr(bind_addr)
        .map_err(|e| SwapError::Other(e.to_string()))?
        .bind()
        .await
        .map_err(|e| SwapError::Other(e.to_string()))
}

/// Direct addressing information for a bound local endpoint.
pub fn local_endpoint_addr(endpoint: &Endpoint) -> iroh::EndpointAddr {
    endpoint_addr(endpoint, BindMode::Loopback)
}

/// Addressing information advertised in a maker ticket.
pub fn endpoint_addr(endpoint: &Endpoint, mode: BindMode) -> iroh::EndpointAddr {
    let mut addr = iroh::EndpointAddr::new(endpoint.id());
    let sockets = endpoint.bound_sockets();
    let port = sockets
        .iter()
        .find(|socket| socket.is_ipv4())
        .or_else(|| sockets.first())
        .map(SocketAddr::port);

    match mode {
        BindMode::Loopback => {
            for socket in sockets {
                addr = addr.with_ip_addr(socket);
            }
        }
        BindMode::Lan => {
            if let Some(port) = port {
                addr = addr.with_ip_addr(SocketAddr::from((Ipv4Addr::LOCALHOST, port)));
                for ip in lan_ipv4_addrs() {
                    addr = addr.with_ip_addr(SocketAddr::from((ip, port)));
                }
            }
        }
    }

    if addr.ip_addrs().next().is_none() {
        endpoint.addr()
    } else {
        addr
    }
}

fn lan_ipv4_addrs() -> Vec<Ipv4Addr> {
    let mut out = Vec::new();
    let Ok(ifaces) = if_addrs::get_if_addrs() else {
        return out;
    };
    for iface in ifaces {
        if iface.is_loopback() {
            continue;
        }
        if let IpAddr::V4(ip) = iface.ip() {
            if ip.is_unspecified() || ip.is_link_local() || ip.is_broadcast() {
                continue;
            }
            if !out.contains(&ip) {
                out.push(ip);
            }
        }
    }
    out
}

pub const TRANSPORT_NOTE: &str = "iroh 1.7 QUIC with default hybrid X25519MLKEM768 TLS; local tests disable relays and dial 127.0.0.1 directly";

pub const APP_TRANSPORT_NOTE: &str = "iroh 1.7 QUIC with default hybrid X25519MLKEM768 TLS; the app binds LAN addresses with relays disabled, so both devices should share a reachable network";
