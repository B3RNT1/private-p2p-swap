use serde::{Deserialize, Serialize};

use crate::error::{Result, SwapError};
use crate::pair::SwapPair;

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
    Regtest,
    Signet,
    Stagenet,
}

impl Network {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LocalSim => "local_sim",
            Self::Testnet => "testnet",
            Self::Simnet => "simnet",
            Self::Regtest => "regtest",
            Self::Signet => "signet",
            Self::Stagenet => "stagenet",
        }
    }

    /// Kaspa address human-readable prefix for this network.
    pub fn kas_hrp(self) -> &'static str {
        match self {
            Self::LocalSim | Self::Simnet | Self::Regtest => "kaspasim",
            Self::Testnet | Self::Signet | Self::Stagenet => "kaspatest",
        }
    }

    /// ZKAS address human-readable prefix for this network.
    pub fn zkas_hrp(self) -> &'static str {
        match self {
            Self::LocalSim | Self::Simnet | Self::Regtest => "zkassim",
            Self::Testnet | Self::Signet | Self::Stagenet => "zkastest",
        }
    }

    /// Parse a network name, refusing mainnet and unknown values.
    pub fn parse(name: &str) -> Result<Self> {
        let normalized = name.trim().to_ascii_lowercase().replace('-', "_");
        match normalized.as_str() {
            "local_sim" | "localsim" | "local" => Ok(Self::LocalSim),
            "testnet" | "kaspatest" | "zkastest" | "bitcoin_testnet" | "zcash_testnet"
            | "zec_testnet" | "zmr_testnet" | "xmr_testnet" | "sepolia" | "usdt_testnet"
            | "erc20test" => Ok(Self::Testnet),
            "simnet" | "kaspasim" | "zkassim" | "usdtsim" | "usdt_sim" => Ok(Self::Simnet),
            "regtest" | "bitcoin_regtest" | "btc_regtest" | "zcash_regtest" => Ok(Self::Regtest),
            "signet" | "bitcoin_signet" | "btc_signet" => Ok(Self::Signet),
            "stagenet" | "xmr_stagenet" | "monero_stagenet" => Ok(Self::Stagenet),
            "mainnet" | "main" | "kaspa" | "zkas" | "kaspa_mainnet" | "zkas_mainnet"
            | "bitcoin" | "btc" | "btc_mainnet" | "bitcoin_mainnet" | "monero" | "xmr"
            | "xmr_mainnet" | "zcash" | "zec" | "zec_mainnet" | "zmr" | "zecnero"
            | "zmr_mainnet" | "ethereum" | "eth" | "eth_mainnet" | "usdt" | "usdt_mainnet"
            | "tron" | "trx" | "tron_mainnet" | "omni" => Err(SwapError::MainnetRefused(format!(
                "network '{name}' is a mainnet identifier"
            ))),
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

/// Reject any address whose prefix is a known mainnet identifier.
pub fn reject_mainnet_address(address: &str) -> Result<()> {
    let trimmed = address.trim();
    if trimmed.is_empty() {
        return Err(SwapError::InvalidAddress {
            network: "unknown".into(),
            reason: "address is empty".into(),
        });
    }

    if let Some((hrp, _)) = trimmed.split_once(':') {
        let hrp = hrp.to_ascii_lowercase();
        if matches!(
            hrp.as_str(),
            "kaspa"
                | "zkas"
                | "btc"
                | "bitcoin"
                | "xmr"
                | "zec"
                | "zmr"
                | "usdt"
                | "eth"
                | "ethereum"
                | "tron"
                | "trx"
        ) {
            return Err(SwapError::MainnetRefused(format!(
                "address prefix '{hrp}:' is mainnet-only"
            )));
        }
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("bc1") {
        return Err(SwapError::MainnetRefused(
            "Bitcoin mainnet prefix 'bc1' is refused".into(),
        ));
    }
    if is_legacy_btc_mainnet(trimmed) {
        return Err(SwapError::MainnetRefused(
            "Bitcoin mainnet legacy prefix '1' or '3' is refused".into(),
        ));
    }
    if is_xmr_mainnet(trimmed) {
        return Err(SwapError::MainnetRefused(
            "Monero mainnet prefix '4' or '8' is refused".into(),
        ));
    }
    if lower.starts_with("u1")
        || lower.starts_with("zs1")
        || (trimmed.starts_with("t1") && trimmed.len() >= 26)
        || (trimmed.starts_with("t3") && trimmed.len() >= 26)
    {
        return Err(SwapError::MainnetRefused(
            "Zcash mainnet prefix 'u1', 'zs1', 't1', or 't3' is refused".into(),
        ));
    }
    if lower.starts_with("nu1")
        || lower.starts_with("ns1")
        || (trimmed.starts_with("N1") && trimmed.len() == 35)
        || (trimmed.starts_with("N3") && trimmed.len() == 35)
    {
        return Err(SwapError::MainnetRefused(
            "Zecnero mainnet prefix 'nu1', 'ns', 'N1', or 'N3' is refused".into(),
        ));
    }
    if is_eth_hex_address(trimmed) {
        return Err(SwapError::MainnetRefused(
            "bare Ethereum 0x addresses are refused; use a sepolia:/erc20test:/usdtsim: test prefix"
                .into(),
        ));
    }
    if is_tron_mainnet(trimmed) {
        return Err(SwapError::MainnetRefused(
            "Tron mainnet USDT prefix 'T' is refused".into(),
        ));
    }
    Ok(())
}

/// Validate that `address` belongs to `network` and is not a mainnet address.
pub fn validate_address(network: Network, address: &str, kind: AddressKind) -> Result<()> {
    match kind {
        AddressKind::Kas => validate_kas_address(network, address),
        AddressKind::Zkas => validate_zkas_address(network, address),
        AddressKind::Base(pair) => validate_pair_address(pair, network, address, AddressSide::Base),
        AddressKind::Quote(pair) => {
            validate_pair_address(pair, network, address, AddressSide::Quote)
        }
    }
}

/// Validate a base or quote address for a specific pair.
pub fn validate_pair_address(
    pair: SwapPair,
    network: Network,
    address: &str,
    side: AddressSide,
) -> Result<()> {
    reject_mainnet_address(address)?;
    match side {
        AddressSide::Quote => validate_zkas_address(network, address),
        AddressSide::Base => match pair {
            SwapPair::KasZkas => validate_kas_address(network, address),
            SwapPair::BtcZkas => validate_btc_address(network, address),
            SwapPair::XmrZkas => validate_xmr_address(network, address),
            SwapPair::ZecZkas => validate_zec_address(network, address),
            SwapPair::ZmrZkas => validate_zmr_address(network, address),
            SwapPair::UsdtZkas => validate_usdt_address(network, address),
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressKind {
    Kas,
    Zkas,
    Base(SwapPair),
    Quote(SwapPair),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressSide {
    Base,
    Quote,
}

/// Build a local/simnet/testnet address from an HRP and hex payload.
pub fn format_address(hrp: &str, payload_hex: &str) -> String {
    format!("{hrp}:{payload_hex}")
}

/// Prototype demo address for a pair leg on `network`.
pub fn demo_address(
    pair: SwapPair,
    network: Network,
    side: AddressSide,
    payload_hex: &str,
) -> String {
    match side {
        AddressSide::Quote => format_address(network.zkas_hrp(), payload_hex),
        AddressSide::Base => match pair {
            SwapPair::KasZkas => format_address(network.kas_hrp(), payload_hex),
            SwapPair::BtcZkas => match network {
                Network::Regtest | Network::LocalSim | Network::Simnet => {
                    format!("bcrt1{payload_hex}")
                }
                Network::Testnet | Network::Signet | Network::Stagenet => {
                    format!("tb1{payload_hex}")
                }
            },
            SwapPair::XmrZkas => match network {
                Network::Stagenet => format!("5{payload_hex}"),
                Network::Testnet => format!("9{payload_hex}"),
                Network::LocalSim | Network::Simnet | Network::Regtest | Network::Signet => {
                    format_address("xmrsim", payload_hex)
                }
            },
            SwapPair::ZecZkas => match network {
                Network::Regtest => format_address("zecreg", payload_hex),
                Network::LocalSim | Network::Simnet => format!("tm{payload_hex}"),
                Network::Testnet | Network::Signet | Network::Stagenet => {
                    format!("utest1{payload_hex}")
                }
            },
            SwapPair::ZmrZkas => match network {
                Network::LocalSim | Network::Simnet | Network::Regtest => {
                    format_address("zmrsim", payload_hex)
                }
                Network::Testnet | Network::Signet | Network::Stagenet => {
                    format!("nutest1{payload_hex}")
                }
            },
            SwapPair::UsdtZkas => match network {
                Network::LocalSim | Network::Simnet | Network::Regtest => {
                    format_address("usdtsim", payload_hex)
                }
                Network::Testnet | Network::Signet | Network::Stagenet => {
                    format_address("sepolia", payload_hex)
                }
            },
        },
    }
}

fn validate_kas_address(network: Network, address: &str) -> Result<()> {
    reject_mainnet_address(address)?;
    validate_hrp_payload(network, address, network.kas_hrp())
}

fn validate_zkas_address(network: Network, address: &str) -> Result<()> {
    reject_mainnet_address(address)?;
    validate_hrp_payload(network, address, network.zkas_hrp())
}

fn validate_hrp_payload(network: Network, address: &str, expected: &str) -> Result<()> {
    let trimmed = address.trim();
    let Some((hrp, payload)) = trimmed.split_once(':') else {
        return Err(SwapError::InvalidAddress {
            network: network.to_string(),
            reason: format!("address '{trimmed}' is missing a network prefix"),
        });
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

fn validate_btc_address(network: Network, address: &str) -> Result<()> {
    let trimmed = address.trim();
    let lower = trimmed.to_ascii_lowercase();
    let allowed = match network {
        Network::Regtest | Network::LocalSim | Network::Simnet => {
            lower.starts_with("bcrt1")
                || lower.starts_with("btcreg:")
                || lower.starts_with("btcsign:")
        }
        Network::Testnet | Network::Signet | Network::Stagenet => {
            lower.starts_with("tb1")
                || lower.starts_with("btctest:")
                || lower.starts_with("btcsign:")
        }
    };
    if !allowed {
        return Err(SwapError::InvalidAddress {
            network: network.to_string(),
            reason: format!(
                "BTC address '{trimmed}' is not a testnet/regtest/signet prefix (tb1/bcrt1)"
            ),
        });
    }
    if trimmed.len() < 8 {
        return Err(SwapError::InvalidAddress {
            network: network.to_string(),
            reason: "BTC address payload is too short".into(),
        });
    }
    Ok(())
}

fn validate_xmr_address(network: Network, address: &str) -> Result<()> {
    let trimmed = address.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("xmrsim:")
        || lower.starts_with("xmrstage:")
        || lower.starts_with("xmrtest:")
    {
        return Ok(());
    }
    let first = trimmed.chars().next().unwrap_or('\0');
    let allowed = match network {
        Network::Stagenet => matches!(first, '5' | '7'),
        Network::Testnet => matches!(first, '9' | 'A' | 'B'),
        Network::LocalSim | Network::Simnet | Network::Regtest | Network::Signet => {
            matches!(first, '5' | '7' | '9' | 'A' | 'B')
        }
    };
    if !allowed {
        return Err(SwapError::InvalidAddress {
            network: network.to_string(),
            reason: format!("XMR address '{trimmed}' is not a stagenet/testnet/simnet prefix"),
        });
    }
    Ok(())
}

fn validate_zec_address(network: Network, address: &str) -> Result<()> {
    let trimmed = address.trim();
    let lower = trimmed.to_ascii_lowercase();
    let allowed = lower.starts_with("utest1")
        || lower.starts_with("ztestsapling")
        || trimmed.starts_with("tm")
        || trimmed.starts_with("t2")
        || lower.starts_with("zectest:")
        || lower.starts_with("zecreg:")
        || lower.starts_with("zecsim:");
    if !allowed {
        return Err(SwapError::InvalidAddress {
            network: network.to_string(),
            reason: format!(
                "ZEC address '{trimmed}' is not a testnet/regtest prefix (utest1/ztestsapling/tm)"
            ),
        });
    }
    let _ = network;
    Ok(())
}

fn validate_zmr_address(network: Network, address: &str) -> Result<()> {
    let trimmed = address.trim();
    let lower = trimmed.to_ascii_lowercase();
    let allowed = lower.starts_with("nutest1")
        || lower.starts_with("ntestsapling")
        || trimmed.starts_with("nm")
        || trimmed.starts_with("n2")
        || lower.starts_with("zmrsim:")
        || lower.starts_with("zmrtest:");
    if !allowed {
        return Err(SwapError::InvalidAddress {
            network: network.to_string(),
            reason: format!(
                "ZMR address '{trimmed}' is not a testnet/simnet prefix (nutest1/nm/zmrsim:)"
            ),
        });
    }
    let _ = network;
    Ok(())
}

fn validate_usdt_address(network: Network, address: &str) -> Result<()> {
    let trimmed = address.trim();
    let lower = trimmed.to_ascii_lowercase();
    let allowed = lower.starts_with("usdtsim:")
        || lower.starts_with("sepolia:")
        || lower.starts_with("erc20test:")
        || lower.starts_with("usdttest:");
    if !allowed {
        return Err(SwapError::InvalidAddress {
            network: network.to_string(),
            reason: format!(
                "USDT address '{trimmed}' is not a test/simnet prefix (usdtsim:/sepolia:/erc20test:)"
            ),
        });
    }
    let Some((_, payload)) = trimmed.split_once(':') else {
        return Err(SwapError::InvalidAddress {
            network: network.to_string(),
            reason: "USDT address is missing a network prefix".into(),
        });
    };
    if payload.is_empty() {
        return Err(SwapError::InvalidAddress {
            network: network.to_string(),
            reason: "USDT address payload is empty".into(),
        });
    }
    Ok(())
}

fn is_eth_hex_address(address: &str) -> bool {
    let lower = address.to_ascii_lowercase();
    lower.starts_with("0x")
        && lower.len() == 42
        && lower.as_bytes()[2..].iter().all(|b| b.is_ascii_hexdigit())
}

fn is_tron_mainnet(address: &str) -> bool {
    address.starts_with('T')
        && address.len() == 34
        && address.chars().all(|c| c.is_ascii_alphanumeric())
}

fn is_legacy_btc_mainnet(address: &str) -> bool {
    let len = address.len();
    (address.starts_with('1') || address.starts_with('3')) && (26..=35).contains(&len)
}

fn is_xmr_mainnet(address: &str) -> bool {
    let len = address.len();
    (address.starts_with('4') || address.starts_with('8')) && (len == 95 || len == 106)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_allows_prototype_networks() {
        assert_eq!(Network::parse("local_sim").unwrap(), Network::LocalSim);
        assert_eq!(Network::parse("testnet").unwrap(), Network::Testnet);
        assert_eq!(Network::parse("simnet").unwrap(), Network::Simnet);
        assert_eq!(Network::parse("regtest").unwrap(), Network::Regtest);
        assert_eq!(Network::parse("signet").unwrap(), Network::Signet);
        assert_eq!(Network::parse("stagenet").unwrap(), Network::Stagenet);
    }

    #[test]
    fn parse_refuses_mainnet_aliases() {
        for name in [
            "mainnet", "MAINNET", "kaspa", "zkas", "main", "bitcoin", "xmr", "zec", "zmr",
            "ethereum", "usdt", "tron",
        ] {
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
        assert!(matches!(
            reject_mainnet_address("bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t4").unwrap_err(),
            SwapError::MainnetRefused(_)
        ));
        assert!(matches!(
            reject_mainnet_address("1BoatSLRHtKNngkdXEeobR76b53LETtpyT").unwrap_err(),
            SwapError::MainnetRefused(_)
        ));
    }

    #[test]
    fn accepts_matching_prototype_addresses() {
        validate_address(Network::LocalSim, "kaspasim:abcd1234", AddressKind::Kas).unwrap();
        validate_address(Network::Testnet, "zkastest:ff00aa", AddressKind::Zkas).unwrap();
        validate_pair_address(
            SwapPair::BtcZkas,
            Network::Regtest,
            "bcrt1qdemo0001",
            AddressSide::Base,
        )
        .unwrap();
        validate_pair_address(
            SwapPair::XmrZkas,
            Network::LocalSim,
            "xmrsim:abcd",
            AddressSide::Base,
        )
        .unwrap();
        validate_pair_address(
            SwapPair::ZecZkas,
            Network::Testnet,
            "utest1demoaddr",
            AddressSide::Base,
        )
        .unwrap();
        validate_pair_address(
            SwapPair::ZmrZkas,
            Network::Testnet,
            "nutest1demoaddr",
            AddressSide::Base,
        )
        .unwrap();
        validate_pair_address(
            SwapPair::UsdtZkas,
            Network::LocalSim,
            "usdtsim:abcd1234",
            AddressSide::Base,
        )
        .unwrap();
        validate_pair_address(
            SwapPair::UsdtZkas,
            Network::Testnet,
            "sepolia:abcd1234",
            AddressSide::Base,
        )
        .unwrap();
        validate_pair_address(
            SwapPair::UsdtZkas,
            Network::Testnet,
            "erc20test:abcd1234",
            AddressSide::Base,
        )
        .unwrap();
    }

    #[test]
    fn rejects_pair_mainnet_addresses() {
        assert!(validate_pair_address(
            SwapPair::BtcZkas,
            Network::Testnet,
            "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t4",
            AddressSide::Base,
        )
        .is_err());
        let xmr_main = format!("4{}", "A".repeat(94));
        assert!(matches!(
            validate_pair_address(
                SwapPair::XmrZkas,
                Network::Stagenet,
                &xmr_main,
                AddressSide::Base
            )
            .unwrap_err(),
            SwapError::MainnetRefused(_)
        ));
        assert!(validate_pair_address(
            SwapPair::ZecZkas,
            Network::Testnet,
            "u1mainnetorchardaddress",
            AddressSide::Base,
        )
        .is_err());
        assert!(validate_pair_address(
            SwapPair::ZmrZkas,
            Network::Testnet,
            "nu1mainnetorchardaddress",
            AddressSide::Base,
        )
        .is_err());
        assert!(matches!(
            validate_pair_address(
                SwapPair::UsdtZkas,
                Network::Testnet,
                "0xdac17f958d2ee523a2206206994597c13d831ec7",
                AddressSide::Base,
            )
            .unwrap_err(),
            SwapError::MainnetRefused(_)
        ));
        assert!(matches!(
            validate_pair_address(
                SwapPair::UsdtZkas,
                Network::Testnet,
                "TXYZopYRdj2D9XRtbG411XZZ3kM5VkAeBf",
                AddressSide::Base,
            )
            .unwrap_err(),
            SwapError::MainnetRefused(_)
        ));
        assert!(validate_pair_address(
            SwapPair::UsdtZkas,
            Network::Testnet,
            "usdt:mainnetpayload",
            AddressSide::Base,
        )
        .is_err());
    }
}
