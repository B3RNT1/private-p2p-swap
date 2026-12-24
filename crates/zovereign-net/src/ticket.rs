//! Copy/paste tickets for local iroh endpoints.

use iroh::EndpointAddr;
use serde::{Deserialize, Serialize};
use zovereign_core::{Result, SwapError, SwapPair};

pub const TICKET_HRP: &str = "zovticket";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PeerTicket {
    pub pair: SwapPair,
    pub endpoint: EndpointAddr,
}

impl PeerTicket {
    pub fn encode(&self) -> Result<String> {
        let json = serde_json::to_vec(self).map_err(|e| SwapError::Other(e.to_string()))?;
        Ok(format!("{TICKET_HRP}{}", hex::encode(json)))
    }

    pub fn decode(ticket: &str) -> Result<Self> {
        let trimmed = ticket.trim();
        let payload = trimmed
            .strip_prefix(TICKET_HRP)
            .ok_or_else(|| SwapError::Other(format!("ticket must start with {TICKET_HRP}")))?;
        let json = hex::decode(payload).map_err(|e| SwapError::Other(e.to_string()))?;
        serde_json::from_slice(&json).map_err(|e| SwapError::Other(e.to_string()))
    }
}
