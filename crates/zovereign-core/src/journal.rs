use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Result, SwapError};
use crate::network::Network;
use crate::offer::SwapOffer;
use crate::session::{SwapRole, SwapState};

pub const JOURNAL_SCHEMA_VERSION: u32 = 1;

/// Atomic pre-lock recovery journal.
///
/// Clients MUST persist this file (`write temp -> rename`) before broadcasting
/// any lock. Secrets stored here are local recovery material and must stay
/// on the user's device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryJournal {
    pub schema_version: u32,
    pub swap_id: String,
    pub network: Network,
    pub role: SwapRole,
    pub state: SwapState,
    pub offer: SwapOffer,
    pub kas_lock_id: Option<String>,
    pub zkas_lock_id: Option<String>,
    pub t_kas_refund_secs: u64,
    pub t_zkas_refund_secs: u64,
    /// Hex-encoded local adaptor share. Required to finish claim or refund.
    pub local_share_hex: String,
    /// Hex-encoded counterparty adaptor public point.
    pub counterparty_adaptor_hex: String,
    /// Hex-encoded pre-signed refund adaptor, if this peer holds one.
    pub refund_adaptor_hex: Option<String>,
}

impl RecoveryJournal {
    pub fn validate(&self) -> Result<()> {
        if self.schema_version != JOURNAL_SCHEMA_VERSION {
            return Err(SwapError::Journal(format!(
                "unsupported journal schema {}, expected {}",
                self.schema_version, JOURNAL_SCHEMA_VERSION
            )));
        }
        self.offer.validate()?;
        if self.local_share_hex.is_empty() {
            return Err(SwapError::Journal(
                "journal is missing the local adaptor share".into(),
            ));
        }
        Ok(())
    }

    /// Atomically write the journal (`<path>.tmp` then rename).
    pub fn save_atomic(&self, path: &Path) -> Result<()> {
        self.validate()?;
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).map_err(|e| SwapError::Journal(e.to_string()))?;
        }
        let tmp = tmp_path(path);
        let json =
            serde_json::to_vec_pretty(self).map_err(|e| SwapError::Journal(e.to_string()))?;
        fs::write(&tmp, json).map_err(|e| SwapError::Journal(e.to_string()))?;
        fs::rename(&tmp, path).map_err(|e| SwapError::Journal(e.to_string()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))
                .map_err(|e| SwapError::Journal(e.to_string()))?;
        }
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self> {
        let bytes = fs::read(path).map_err(|e| SwapError::Journal(e.to_string()))?;
        let journal: Self =
            serde_json::from_slice(&bytes).map_err(|e| SwapError::Journal(e.to_string()))?;
        journal.validate()?;
        Ok(journal)
    }
}

fn tmp_path(path: &Path) -> std::path::PathBuf {
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".tmp");
    std::path::PathBuf::from(tmp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::Network;
    use crate::offer::{MakerSide, SwapOffer, OFFER_VERSION};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn sample_journal() -> RecoveryJournal {
        let offer = SwapOffer {
            version: OFFER_VERSION,
            offer_id: "j1".into(),
            network: Network::Simnet,
            pair: crate::pair::SwapPair::KasZkas,
            maker_side: MakerSide::SellZkas,
            kas_amount_sompi: 10,
            zkas_amount_zats: 5,
            maker_kas_address: "kaspasim:aa11".into(),
            maker_zkas_address: "zkassim:bb22".into(),
            t_kas_refund_secs: 15,
            t_zkas_refund_secs: 40,
            created_unix: 2,
        };
        RecoveryJournal {
            schema_version: JOURNAL_SCHEMA_VERSION,
            swap_id: "swap-j1".into(),
            network: Network::Simnet,
            role: SwapRole::Maker,
            state: SwapState::JournalPersisted,
            t_kas_refund_secs: offer.t_kas_refund_secs,
            t_zkas_refund_secs: offer.t_zkas_refund_secs,
            offer,
            kas_lock_id: None,
            zkas_lock_id: None,
            local_share_hex: "11".repeat(32),
            counterparty_adaptor_hex: "02".to_string() + &"22".repeat(32),
            refund_adaptor_hex: None,
        }
    }

    #[test]
    fn journal_roundtrip_reload() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("zov-journal-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("swap.journal.json");
        let journal = sample_journal();
        journal.save_atomic(&path).unwrap();
        let loaded = RecoveryJournal::load(&path).unwrap();
        assert_eq!(loaded, journal);
        let _ = fs::remove_dir_all(&dir);
    }
}
