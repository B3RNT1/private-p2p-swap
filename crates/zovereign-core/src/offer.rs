use bech32::{Bech32, Hrp};
use serde::{Deserialize, Serialize};

use crate::error::{Result, SwapError};
use crate::network::{validate_pair_address, AddressSide, Network};
use crate::pair::{default_pair, SwapPair};

pub const OFFER_VERSION: u32 = 1;
pub const OFFER_HRP: &str = "zovoffer";

/// Which asset the maker is selling.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MakerSide {
    /// Maker holds shielded ZKAS and wants the base asset. Matches the SPEC Track 1 poster.
    #[serde(alias = "sell_zkas")]
    SellQuote,
    /// Maker holds the base asset and wants shielded ZKAS.
    #[serde(alias = "sell_kas")]
    SellBase,
}

impl MakerSide {
    /// Compatibility alias used by the original KAS↔ZKAS demo.
    #[allow(non_upper_case_globals)]
    pub const SellZkas: Self = Self::SellQuote;
    /// Compatibility alias used by the original KAS↔ZKAS demo.
    #[allow(non_upper_case_globals)]
    pub const SellKas: Self = Self::SellBase;
}

/// Serializable swap offer blob.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwapOffer {
    pub version: u32,
    pub offer_id: String,
    #[serde(default = "default_pair")]
    pub pair: SwapPair,
    pub network: Network,
    pub maker_side: MakerSide,
    #[serde(alias = "kas_amount_sompi", alias = "base_amount")]
    pub kas_amount_sompi: u64,
    #[serde(alias = "zkas_amount_zats", alias = "quote_amount")]
    pub zkas_amount_zats: u64,
    #[serde(alias = "maker_kas_address", alias = "maker_base_address")]
    pub maker_kas_address: String,
    #[serde(alias = "maker_zkas_address", alias = "maker_quote_address")]
    pub maker_zkas_address: String,
    /// Seconds after the base-leg lock before the base holder may refund.
    #[serde(alias = "t_kas_refund_secs", alias = "t_base_refund_secs")]
    pub t_kas_refund_secs: u64,
    /// Seconds after the ZKAS lock before the ZKAS holder may refund. Must be > `t_kas_refund_secs`.
    #[serde(alias = "t_zkas_refund_secs", alias = "t_quote_refund_secs")]
    pub t_zkas_refund_secs: u64,
    pub created_unix: u64,
}

impl SwapOffer {
    pub fn base_amount(&self) -> u64 {
        self.kas_amount_sompi
    }

    pub fn quote_amount(&self) -> u64 {
        self.zkas_amount_zats
    }

    pub fn maker_base_address(&self) -> &str {
        &self.maker_kas_address
    }

    pub fn maker_quote_address(&self) -> &str {
        &self.maker_zkas_address
    }

    pub fn validate(&self) -> Result<()> {
        if self.version != OFFER_VERSION {
            return Err(SwapError::InvalidOffer(format!(
                "unsupported offer version {}",
                self.version
            )));
        }
        if self.offer_id.trim().is_empty() {
            return Err(SwapError::InvalidOffer("offer_id is empty".into()));
        }
        if self.kas_amount_sompi == 0 || self.zkas_amount_zats == 0 {
            return Err(SwapError::InvalidOffer(
                "swap amounts must be greater than zero".into(),
            ));
        }
        if self.t_kas_refund_secs == 0 || self.t_zkas_refund_secs == 0 {
            return Err(SwapError::InvalidOffer(
                "refund timeouts must be greater than zero".into(),
            ));
        }
        if self.t_zkas_refund_secs <= self.t_kas_refund_secs {
            return Err(SwapError::InvalidOffer(
                "staggered timelocks require t_zkas_refund_secs > t_kas_refund_secs because ZKAS is locked first".into(),
            ));
        }
        validate_pair_address(
            self.pair,
            self.network,
            &self.maker_kas_address,
            AddressSide::Base,
        )?;
        validate_pair_address(
            self.pair,
            self.network,
            &self.maker_zkas_address,
            AddressSide::Quote,
        )?;
        Ok(())
    }

    pub fn to_json(&self) -> Result<String> {
        self.validate()?;
        serde_json::to_string_pretty(self).map_err(|e| SwapError::InvalidOffer(e.to_string()))
    }

    pub fn from_json(json: &str) -> Result<Self> {
        let offer: Self =
            serde_json::from_str(json).map_err(|e| SwapError::InvalidOffer(e.to_string()))?;
        offer.validate()?;
        Ok(offer)
    }

    /// Encode the offer as a bech32 blob (`zovoffer1...`) for copy/paste transport.
    pub fn to_bech32(&self) -> Result<String> {
        self.validate()?;
        let json = serde_json::to_vec(self).map_err(|e| SwapError::InvalidOffer(e.to_string()))?;
        let hrp = Hrp::parse(OFFER_HRP).map_err(|e| SwapError::InvalidOffer(e.to_string()))?;
        bech32::encode::<Bech32>(hrp, &json).map_err(|e| SwapError::InvalidOffer(e.to_string()))
    }

    pub fn from_bech32(blob: &str) -> Result<Self> {
        let (hrp, data) =
            bech32::decode(blob.trim()).map_err(|e| SwapError::InvalidOffer(e.to_string()))?;
        if hrp.as_str() != OFFER_HRP {
            return Err(SwapError::InvalidOffer(format!(
                "expected offer HRP '{OFFER_HRP}', got '{}'",
                hrp.as_str()
            )));
        }
        let offer: Self =
            serde_json::from_slice(&data).map_err(|e| SwapError::InvalidOffer(e.to_string()))?;
        offer.validate()?;
        Ok(offer)
    }

    /// Parse either JSON or a `zovoffer1...` blob.
    pub fn parse_blob(input: &str) -> Result<Self> {
        let trimmed = input.trim();
        if trimmed.starts_with('{') {
            Self::from_json(trimmed)
        } else {
            Self::from_bech32(trimmed)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_offer(network: Network) -> SwapOffer {
        SwapOffer {
            version: OFFER_VERSION,
            offer_id: "offer-1".into(),
            pair: SwapPair::KasZkas,
            network,
            maker_side: MakerSide::SellZkas,
            kas_amount_sompi: 100_000_000,
            zkas_amount_zats: 50_000_000,
            maker_kas_address: format!("{}:aabbccdd", network.kas_hrp()),
            maker_zkas_address: format!("{}:11223344", network.zkas_hrp()),
            t_kas_refund_secs: 30,
            t_zkas_refund_secs: 90,
            created_unix: 1_797_000_000,
        }
    }

    #[test]
    fn json_and_bech32_roundtrip() {
        let offer = sample_offer(Network::LocalSim);
        let json = offer.to_json().unwrap();
        assert_eq!(SwapOffer::from_json(&json).unwrap(), offer);
        let blob = offer.to_bech32().unwrap();
        assert!(blob.starts_with("zovoffer1"));
        assert_eq!(SwapOffer::from_bech32(&blob).unwrap(), offer);
    }

    #[test]
    fn offer_refuses_mainnet_addresses() {
        let mut offer = sample_offer(Network::Testnet);
        offer.maker_kas_address =
            "kaspa:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqkx9awp4e".into();
        let err = offer.validate().unwrap_err();
        assert!(matches!(err, SwapError::MainnetRefused(_)));
    }

    #[test]
    fn legacy_offer_without_pair_defaults_to_kas_zkas() {
        let json = r#"{
            "version": 1,
            "offer_id": "legacy",
            "network": "local_sim",
            "maker_side": "sell_zkas",
            "kas_amount_sompi": 1,
            "zkas_amount_zats": 1,
            "maker_kas_address": "kaspasim:aa",
            "maker_zkas_address": "zkassim:bb",
            "t_kas_refund_secs": 10,
            "t_zkas_refund_secs": 20,
            "created_unix": 1
        }"#;
        let offer = SwapOffer::from_json(json).unwrap();
        assert_eq!(offer.pair, SwapPair::KasZkas);
    }
}
