//! Local 2-peer coordinator used by the CLI demos and integration tests.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use zovereign_core::{
    MakerSide, Network, Result, SwapEngine, SwapError, SwapOffer, SwapRole, OFFER_VERSION,
};
use zovereign_keystore::{init_keystore, unlock_keystore, KdfParams, PartySecrets};

use crate::engine::{KasZkasEngine, SwapBoard};
use crate::ledger::LocalSimLedger;

const DEMO_PASSWORD: &str = "zovereign-demo-password";
const KAS_AMOUNT: u64 = 100_000_000;
const ZKAS_AMOUNT: u64 = 50_000_000;
const T_KAS: u64 = 30;
const T_ZKAS: u64 = 90;

/// Outcome of a local demo run.
#[derive(Clone, Debug)]
pub struct DemoReport {
    pub path: String,
    pub maker_kas: u64,
    pub maker_zkas: u64,
    pub taker_kas: u64,
    pub taker_zkas: u64,
    pub maker_journal: PathBuf,
    pub taker_journal: PathBuf,
}

#[derive(Clone, Copy, Debug)]
pub enum DemoKind {
    Happy,
    RefundMaker,
    RefundTaker,
}

/// Run a 2-peer local simulation using encrypted keystores and recovery journals.
pub fn run_local_demo(kind: DemoKind, workdir: &Path) -> Result<DemoReport> {
    std::fs::create_dir_all(workdir).map_err(|e| SwapError::Other(e.to_string()))?;
    let maker_ks = workdir.join("maker.keystore.json");
    let taker_ks = workdir.join("taker.keystore.json");
    let maker_journal = workdir.join("maker.journal.json");
    let taker_journal = workdir.join("taker.journal.json");

    write_demo_keystore(&maker_ks, "maker", SwapRole::Maker)?;
    write_demo_keystore(&taker_ks, "taker", SwapRole::Taker)?;

    let maker_unlocked = unlock_keystore(&maker_ks, DEMO_PASSWORD).map_err(SwapError::from)?;
    let taker_unlocked = unlock_keystore(&taker_ks, DEMO_PASSWORD).map_err(SwapError::from)?;

    let ledger = LocalSimLedger::new();
    let board = Arc::new(Mutex::new(SwapBoard::new()));
    let maker = KasZkasEngine::new(
        SwapRole::Maker,
        maker_unlocked.secrets(),
        ledger.clone(),
        board.clone(),
        maker_journal.clone(),
        Network::LocalSim,
    )?;
    let taker = KasZkasEngine::new(
        SwapRole::Taker,
        taker_unlocked.secrets(),
        ledger.clone(),
        board,
        taker_journal.clone(),
        Network::LocalSim,
    )?;

    ledger.credit_zkas(maker.zkas_address(), ZKAS_AMOUNT);
    ledger.credit_kas(taker.kas_address(), KAS_AMOUNT);

    let offer = SwapOffer {
        version: OFFER_VERSION,
        offer_id: format!("demo-{}", unix_now()),
        network: Network::LocalSim,
        pair: zovereign_core::SwapPair::KasZkas,
        maker_side: MakerSide::SellZkas,
        kas_amount_sompi: KAS_AMOUNT,
        zkas_amount_zats: ZKAS_AMOUNT,
        maker_kas_address: maker.kas_address().to_string(),
        maker_zkas_address: maker.zkas_address().to_string(),
        t_kas_refund_secs: T_KAS,
        t_zkas_refund_secs: T_ZKAS,
        created_unix: unix_now(),
    };
    offer.validate()?;

    let mut maker_session = maker.prepare(&offer)?;
    let mut taker_session = taker.prepare(&offer)?;
    maker.finish_handshake(&maker_session)?;
    taker.finish_handshake(&taker_session)?;
    maker.persist_pre_lock_journal(&mut maker_session)?;
    taker.persist_pre_lock_journal(&mut taker_session)?;

    match kind {
        DemoKind::Happy => {
            maker.lock(&mut maker_session)?;
            taker.verify_counterparty(&taker_session)?;
            taker.lock(&mut taker_session)?;
            maker.verify_counterparty(&maker_session)?;
            maker.claim(&mut maker_session)?;
            taker.claim(&mut taker_session)?;
        }
        DemoKind::RefundTaker => {
            maker.lock(&mut maker_session)?;
            // Taker stalls and never locks KAS.
            ledger.advance_time(T_ZKAS);
            maker.refund(&mut maker_session)?;
        }
        DemoKind::RefundMaker => {
            maker.lock(&mut maker_session)?;
            taker.lock(&mut taker_session)?;
            // Maker stalls and never claims KAS.
            ledger.advance_time(T_KAS);
            taker.refund(&mut taker_session)?;
            maker.refund(&mut maker_session)?;
        }
    }

    let _ = maker.reload_journal()?;
    let _ = taker.reload_journal()?;

    Ok(DemoReport {
        path: match kind {
            DemoKind::Happy => "happy".into(),
            DemoKind::RefundMaker => "refund-maker".into(),
            DemoKind::RefundTaker => "refund-taker".into(),
        },
        maker_kas: ledger.kas_balance(maker.kas_address()),
        maker_zkas: ledger.zkas_balance(maker.zkas_address()),
        taker_kas: ledger.kas_balance(taker.kas_address()),
        taker_zkas: ledger.zkas_balance(taker.zkas_address()),
        maker_journal,
        taker_journal,
    })
}

fn write_demo_keystore(path: &Path, label: &str, role: SwapRole) -> Result<()> {
    if path.exists() {
        std::fs::remove_file(path).map_err(|e| SwapError::Other(e.to_string()))?;
    }
    let secrets = PartySecrets::generate();
    init_keystore(zovereign_keystore::InitKeystoreRequest {
        path,
        password: DEMO_PASSWORD,
        label,
        role,
        kdf: KdfParams::for_tests(),
        kas_pubkey_hex: "generated-locally".into(),
        adaptor_commit_hex: "generated-locally".into(),
        secrets,
    })
    .map_err(SwapError::from)?;
    Ok(())
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn demo_password() -> &'static str {
    DEMO_PASSWORD
}
