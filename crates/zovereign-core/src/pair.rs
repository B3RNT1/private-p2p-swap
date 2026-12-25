//! Trading-pair identifiers and adapter status for the modular `SwapEngine` registry.

use serde::{Deserialize, Serialize};

use crate::error::{Result, SwapError};

/// Supported prototype pairs. Each pair quotes a base asset against shielded ZKAS.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SwapPair {
    #[default]
    KasZkas,
    BtcZkas,
    XmrZkas,
    ZecZkas,
    ZmrZkas,
    UsdtZkas,
}

/// Honest execution status for an adapter. None of these are mainnet-ready.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdapterStatus {
    /// Local/simnet protocol simulation with a documented live RPC/node boundary.
    LocalSimnetProtocol,
}

impl AdapterStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LocalSimnetProtocol => {
                "local/simnet protocol simulation; live RPC/node integration is a documented boundary"
            }
        }
    }
}

/// Static metadata shown by `demo pairs` / `pairs list`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairInfo {
    pub pair: SwapPair,
    pub id: &'static str,
    pub base_asset: &'static str,
    pub quote_asset: &'static str,
    pub construction: &'static str,
    pub network_guardrails: &'static str,
    pub status: AdapterStatus,
    pub live_boundary: &'static str,
}

impl SwapPair {
    pub const ALL: [SwapPair; 6] = [
        Self::KasZkas,
        Self::BtcZkas,
        Self::XmrZkas,
        Self::ZecZkas,
        Self::ZmrZkas,
        Self::UsdtZkas,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::KasZkas => "kas-zkas",
            Self::BtcZkas => "btc-zkas",
            Self::XmrZkas => "xmr-zkas",
            Self::ZecZkas => "zec-zkas",
            Self::ZmrZkas => "zmr-zkas",
            Self::UsdtZkas => "usdt-zkas",
        }
    }

    pub fn parse(name: &str) -> Result<Self> {
        let normalized = name.trim().to_ascii_lowercase().replace('_', "-");
        match normalized.as_str() {
            "kas-zkas" | "kaszkas" | "kas/zkas" => Ok(Self::KasZkas),
            "btc-zkas" | "btczkas" | "btc/zkas" => Ok(Self::BtcZkas),
            "xmr-zkas" | "xmrzkas" | "xmr/zkas" => Ok(Self::XmrZkas),
            "zec-zkas" | "zeczkas" | "zec/zkas" => Ok(Self::ZecZkas),
            "zmr-zkas" | "zmrzkas" | "zmr/zkas" => Ok(Self::ZmrZkas),
            "usdt-zkas" | "usdtzkas" | "usdt/zkas" => Ok(Self::UsdtZkas),
            other => Err(SwapError::Other(format!(
                "unsupported swap pair '{other}'; expected kas-zkas, btc-zkas, xmr-zkas, zec-zkas, zmr-zkas, or usdt-zkas"
            ))),
        }
    }

    pub fn base_asset(self) -> &'static str {
        match self {
            Self::KasZkas => "KAS",
            Self::BtcZkas => "BTC",
            Self::XmrZkas => "XMR",
            Self::ZecZkas => "ZEC",
            Self::ZmrZkas => "ZMR",
            Self::UsdtZkas => "USDT",
        }
    }

    pub fn quote_asset(self) -> &'static str {
        "ZKAS"
    }

    pub fn info(self) -> PairInfo {
        match self {
            Self::KasZkas => PairInfo {
                pair: self,
                id: self.as_str(),
                base_asset: "KAS",
                quote_asset: "ZKAS",
                construction: "secp256k1 Schnorr adaptor signatures + Pallas 2-of-2 ZKAS note",
                network_guardrails: "accept kaspasim:/kaspatest: and zkassim:/zkastest:; reject kaspa: and zkas:",
                status: AdapterStatus::LocalSimnetProtocol,
                live_boundary: "Kaspa wRPC + ZKAS gRPC / RKKasZkasSwap VM path is not wired in this prototype",
            },
            Self::BtcZkas => PairInfo {
                pair: self,
                id: self.as_str(),
                base_asset: "BTC",
                quote_asset: "ZKAS",
                construction: "Bitcoin Taproot/Schnorr adaptor signatures + Pallas 2-of-2 ZKAS note",
                network_guardrails: "accept tb1/bcrt1 (and prototype btctest:/btcreg:/btcsign:); reject bc1 and legacy 1/3",
                status: AdapterStatus::LocalSimnetProtocol,
                live_boundary: "Bitcoin Core/signet RPC and Taproot script execution are not wired in this prototype",
            },
            Self::XmrZkas => PairInfo {
                pair: self,
                id: self.as_str(),
                base_asset: "XMR",
                quote_asset: "ZKAS",
                construction: "Ed25519 cross-curve adaptor simulation + Pallas 2-of-2 ZKAS note",
                network_guardrails: "accept stagenet 5/7, testnet 9/A/B, and xmrsim:; reject mainnet 4/8",
                status: AdapterStatus::LocalSimnetProtocol,
                live_boundary: "monerod/wallet-rpc and live CLSAG spend proofs are not wired in this prototype",
            },
            Self::ZecZkas => PairInfo {
                pair: self,
                id: self.as_str(),
                base_asset: "ZEC",
                quote_asset: "ZKAS",
                construction: "transparent ZEC timelock-leg adaptor simulation + Pallas 2-of-2 ZKAS note",
                network_guardrails: "accept utest1/ztestsapling/tm/t2 (and prototype zectest:/zecreg:); reject u1/zs1/t1/t3",
                status: AdapterStatus::LocalSimnetProtocol,
                live_boundary: "zcashd/zebrad RPC, Orchard proving, and live transparent scripts are not wired in this prototype",
            },
            Self::ZmrZkas => PairInfo {
                pair: self,
                id: self.as_str(),
                base_asset: "ZMR",
                quote_asset: "ZKAS",
                construction: "coordinated Orchard 2-of-2 note simulation; SPEC §4.1 notes neither chain has script timelocks",
                network_guardrails: "accept nutest1/ntestsapling/nm/n2 and zmrsim:; reject nu1/N1/N3/ns",
                status: AdapterStatus::LocalSimnetProtocol,
                live_boundary: "zecnerod RPC and live RedPallas adaptor research are not wired; this is not a trustless mainnet construction",
            },
            Self::UsdtZkas => PairInfo {
                pair: self,
                id: self.as_str(),
                base_asset: "USDT",
                quote_asset: "ZKAS",
                construction: "adaptor-compatible ERC-20 HTLC simulation + Pallas 2-of-2 ZKAS note",
                network_guardrails: "accept usdtsim:/sepolia:/erc20test:/usdttest:; reject usdt:/eth:/ethereum: and mainnet Ethereum/Tron/Omni USDT prefixes",
                status: AdapterStatus::LocalSimnetProtocol,
                live_boundary: "live Ethereum/Sepolia RPC and ERC-20 HTLC contract deployment are not wired in this prototype",
            },
        }
    }
}

impl std::fmt::Display for SwapPair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for SwapPair {
    type Err = SwapError;

    fn from_str(s: &str) -> Result<Self> {
        Self::parse(s)
    }
}

/// Default pair used when an older offer blob omitted `pair`.
pub fn default_pair() -> SwapPair {
    SwapPair::KasZkas
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_supported_pairs() {
        for pair in SwapPair::ALL {
            assert_eq!(SwapPair::parse(pair.as_str()).unwrap(), pair);
        }
        assert_eq!(SwapPair::parse("BTC_ZKAS").unwrap(), SwapPair::BtcZkas);
        assert_eq!(SwapPair::parse("USDT/ZKAS").unwrap(), SwapPair::UsdtZkas);
    }

    #[test]
    fn rejects_unknown_pair() {
        assert!(SwapPair::parse("sol-zkas").is_err());
    }
}
