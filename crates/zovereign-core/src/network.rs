use serde::{Deserialize, Serialize};

use crate::error::{Result, SwapError};

/// Networks this prototype is allowed to name.
///
/// Mainnet is intentionally absent. Parsing `"mainnet"` (and common aliases)
/// always fails so a CLI or offer cannot silently target real funds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Network {
    LocalSim,
    Testnet,
    Simnet,
}

impl Network {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LocalSim => "local_sim",
            Self::Testnet => "testnet",
            Self::Simnet => "simnet",
        }
    }

    /// Kaspa address human-readable prefix for this network.
    pub fn kas_hrp(self) -> &'static str {
        match self {
            Self::LocalSim | Self::Simnet => "kaspasim",
            Self::Testnet => "kaspatest",
        }
    }

    /// ZKAS address human-readable prefix for this network.
    pub fn zkas_hrp(self) -> &'static str {
        match self {
            Self::LocalSim | Self::Simnet => "zkassim",
            Self::Testnet => "zkastest",
        }
    }

    /// Parse a network name, refusing mainnet and unknown values.
    pub fn parse(name: &str) -> Result<Self> {
        let normalized = name.trim().to_ascii_lowercase().replace('-', "_");
        match normalized.as_str() {
            "local_sim" | "localsim" | "local" => Ok(Self::LocalSim),
            "testnet" | "kaspatest" | "zkastest" => Ok(Self::Testnet),
            "simnet" | "kaspasim" | "zkassim" => Ok(Self::Simnet),
            "mainnet" | "main" | "kaspa" | "zkas" | "kaspa_mainnet" | "zkas_mainnet" => Err(
                SwapError::MainnetRefused(format!("network '{name}' is a mainnet identifier")),
            ),
            other => Err(SwapError::UnknownNetwork(other.to_string())),
        }
    }
}

impl std::fmt::Display for Network {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for Network {
    type Err = SwapError;

    fn from_str(s: &str) -> Result<Self> {
        Self::parse(s)
    }
}

/// Reject any address whose HRP is a mainnet Kaspa or ZKAS prefix.
pub fn reject_mainnet_address(address: &str) -> Result<()> {
    let trimmed = address.trim();
    let Some((hrp, _)) = trimmed.split_once(':') else {
        return Err(SwapError::InvalidAddress {
            network: "unknown".into(),
            reason: format!("address '{trimmed}' is missing a network prefix"),
        });
    };
    let hrp = hrp.to_ascii_lowercase();
    if hrp == "kaspa" || hrp == "zkas" {
        return Err(SwapError::MainnetRefused(format!(
            "address prefix '{hrp}:' is mainnet-only"
        )));
    }
    Ok(())
}

/// Validate that `address` belongs to `network` and is not a mainnet address.
pub fn validate_address(network: Network, address: &str, kind: AddressKind) -> Result<()> {
    reject_mainnet_address(address)?;
    let trimmed = address.trim();
    let Some((hrp, payload)) = trimmed.split_once(':') else {
        return Err(SwapError::InvalidAddress {
            network: network.to_string(),
            reason: format!("address '{trimmed}' is missing a network prefix"),
        });
    };
    let expected = match kind {
        AddressKind::Kas => network.kas_hrp(),
        AddressKind::Zkas => network.zkas_hrp(),
    };
    if !hrp.eq_ignore_ascii_case(expected) {
        return Err(SwapError::InvalidAddress {
            network: network.to_string(),
            reason: format!("expected prefix '{expected}:', got '{hrp}:'"),
        });
    }
    if payload.is_empty() {
        return Err(SwapError::InvalidAddress {
            network: network.to_string(),
            reason: "address payload is empty".into(),
        });
    }
    if !payload
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == 'q' || c == 'p')
    {
        return Err(SwapError::InvalidAddress {
            network: network.to_string(),
            reason: "address payload contains invalid characters".into(),
        });
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressKind {
    Kas,
    Zkas,
}

/// Build a local/simnet/testnet address from an HRP and hex payload.
pub fn format_address(hrp: &str, payload_hex: &str) -> String {
    format!("{hrp}:{payload_hex}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_allows_prototype_networks() {
        assert_eq!(Network::parse("local_sim").unwrap(), Network::LocalSim);
        assert_eq!(Network::parse("testnet").unwrap(), Network::Testnet);
        assert_eq!(Network::parse("simnet").unwrap(), Network::Simnet);
    }

    #[test]
    fn parse_refuses_mainnet_aliases() {
        for name in ["mainnet", "MAINNET", "kaspa", "zkas", "main"] {
            let err = Network::parse(name).unwrap_err();
            assert!(
                matches!(err, SwapError::MainnetRefused(_)),
                "expected mainnet refusal for {name}, got {err}"
            );
        }
    }

    #[test]
    fn rejects_mainnet_address_prefixes() {
        let kas = "kaspa:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqkx9awp4e";
        let zkas = "zkas:pxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx";
        assert!(matches!(
            reject_mainnet_address(kas).unwrap_err(),
            SwapError::MainnetRefused(_)
        ));
        assert!(matches!(
            reject_mainnet_address(zkas).unwrap_err(),
            SwapError::MainnetRefused(_)
        ));
        assert!(matches!(
            validate_address(Network::LocalSim, kas, AddressKind::Kas).unwrap_err(),
            SwapError::MainnetRefused(_)
        ));
    }

    #[test]
    fn accepts_matching_prototype_addresses() {
        validate_address(Network::LocalSim, "kaspasim:abcd1234", AddressKind::Kas).unwrap();
        validate_address(Network::Testnet, "zkastest:ff00aa", AddressKind::Zkas).unwrap();
    }
}
