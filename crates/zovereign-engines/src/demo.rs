//! Local 2-peer coordinator for every registered pair.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use zovereign_core::{
    demo_address, AddressSide, MakerSide, Network, Result, SwapEngine, SwapError, SwapOffer,
    SwapPair, SwapRole, OFFER_VERSION,
};
use zovereign_engine_kas_zkas::{run_local_demo, DemoKind as KasDemoKind};
use zovereign_keystore::{init_keystore, unlock_keystore, KdfParams, PartySecrets};

use crate::engine::{PairBoard, PairEngine};
use crate::ledger::PairLedger;

const DEMO_PASSWORD: &str = "zovereign-demo-password";
const BASE_AMOUNT: u64 = 100_000_000;
const QUOTE_AMOUNT: u64 = 50_000_000;
const T_BASE: u64 = 30;
const T_QUOTE: u64 = 90;

/// Outcome of a local demo run.
#[derive(Clone, Debug)]
pub struct PairDemoReport {
    pub pair: SwapPair,
    pub path: String,
    pub maker_base: u64,
    pub maker_quote: u64,
    pub taker_base: u64,
    pub taker_quote: u64,
    pub maker_journal: PathBuf,
    pub taker_journal: PathBuf,
}

#[derive(Clone, Copy, Debug)]
pub enum PairDemoKind {
    Happy,
    RefundMaker,
    RefundTaker,
}

impl PairDemoKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Happy => "happy",
            Self::RefundMaker => "refund-maker",
            Self::RefundTaker => "refund-taker",
        }
    }
}

/// Run a 2-peer local simulation for `pair`.
pub fn run_pair_demo(pair: SwapPair, kind: PairDemoKind, workdir: &Path) -> Result<PairDemoReport> {
    if pair == SwapPair::KasZkas {
        return run_kas_demo(kind, workdir);
    }
    run_generic_pair_demo(pair, kind, workdir)
}

fn run_generic_pair_demo(
    pair: SwapPair,
    kind: PairDemoKind,
    workdir: &Path,
) -> Result<PairDemoReport> {
    std::fs::create_dir_all(workdir).map_err(|e| SwapError::Other(e.to_string()))?;
    let maker_ks = workdir.join("maker.keystore.json");
    let taker_ks = workdir.join("taker.keystore.json");
    let maker_journal = workdir.join("maker.journal.json");
    let taker_journal = workdir.join("taker.journal.json");

    write_demo_keystore(&maker_ks, "maker", SwapRole::Maker)?;
    write_demo_keystore(&taker_ks, "taker", SwapRole::Taker)?;

    let maker_unlocked = unlock_keystore(&maker_ks, DEMO_PASSWORD).map_err(SwapError::from)?;
    let taker_unlocked = unlock_keystore(&taker_ks, DEMO_PASSWORD).map_err(SwapError::from)?;

    let ledger = PairLedger::new();
    let board = Arc::new(Mutex::new(PairBoard::new()));
    let maker = PairEngine::new(
        pair,
        SwapRole::Maker,
        maker_unlocked.secrets(),
        ledger.clone(),
        board.clone(),
        maker_journal.clone(),
        Network::LocalSim,
    )?;
    let taker = PairEngine::new(
        pair,
        SwapRole::Taker,
        taker_unlocked.secrets(),
        ledger.clone(),
        board,
        taker_journal.clone(),
        Network::LocalSim,
    )?;

    ledger.credit_quote(maker.quote_address(), QUOTE_AMOUNT);
    ledger.credit_base(taker.base_address(), BASE_AMOUNT);

    let offer = demo_offer(pair, maker.base_address(), maker.quote_address())?;
    let mut maker_session = maker.prepare(&offer)?;
    let mut taker_session = taker.prepare(&offer)?;
    maker.finish_handshake(&maker_session)?;
    taker.finish_handshake(&taker_session)?;
    maker.persist_pre_lock_journal(&mut maker_session)?;
    taker.persist_pre_lock_journal(&mut taker_session)?;

    match kind {
        PairDemoKind::Happy => {
            maker.lock(&mut maker_session)?;
            taker.verify_counterparty(&taker_session)?;
            taker.lock(&mut taker_session)?;
            maker.verify_counterparty(&maker_session)?;
            maker.claim(&mut maker_session)?;
            taker.claim(&mut taker_session)?;
        }
        PairDemoKind::RefundTaker => {
            maker.lock(&mut maker_session)?;
            ledger.advance_time(T_QUOTE);
            maker.refund(&mut maker_session)?;
        }
        PairDemoKind::RefundMaker => {
            maker.lock(&mut maker_session)?;
            taker.lock(&mut taker_session)?;
            ledger.advance_time(T_BASE);
            taker.refund(&mut taker_session)?;
            maker.refund(&mut maker_session)?;
        }
    }

    let _ = maker.reload_journal()?;
    let _ = taker.reload_journal()?;

    Ok(PairDemoReport {
        pair,
        path: kind.as_str().into(),
        maker_base: ledger.base_balance(maker.base_address()),
        maker_quote: ledger.quote_balance(maker.quote_address()),
        taker_base: ledger.base_balance(taker.base_address()),
        taker_quote: ledger.quote_balance(taker.quote_address()),
        maker_journal,
        taker_journal,
    })
}

pub fn demo_offer(pair: SwapPair, maker_base: &str, maker_quote: &str) -> Result<SwapOffer> {
    let offer = SwapOffer {
        version: OFFER_VERSION,
        offer_id: format!("demo-{}-{}", pair.as_str(), unix_now()),
        pair,
        network: Network::LocalSim,
        maker_side: MakerSide::SellQuote,
        kas_amount_sompi: BASE_AMOUNT,
        zkas_amount_zats: QUOTE_AMOUNT,
        maker_kas_address: maker_base.to_string(),
        maker_zkas_address: maker_quote.to_string(),
        t_kas_refund_secs: T_BASE,
        t_zkas_refund_secs: T_QUOTE,
        created_unix: unix_now(),
    };
    offer.validate()?;
    Ok(offer)
}

pub fn sample_mainnet_address(pair: SwapPair) -> &'static str {
    match pair {
        SwapPair::KasZkas => "kaspa:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqkx9awp4e",
        SwapPair::BtcZkas => "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t4",
        SwapPair::XmrZkas => {
            "4AdUndXHHZ6cfufTMvppY6JwXNouMBzSkbLYfpAV5Usx3skxNgYeYTRj5UzqtReoS44qo9mtmXCqY45DJ852K5Jv2684Rge"
        }
        SwapPair::ZecZkas => "u1mainnetorchardaddressxxxxxxxxxxxxxxxxxxxxxxxx",
        SwapPair::ZmrZkas => "nu1mainnetorchardaddressxxxxxxxxxxxxxxxxxxxxxxx",
        SwapPair::UsdtZkas => "0xdac17f958d2ee523a2206206994597c13d831ec7",
    }
}

fn run_kas_demo(kind: PairDemoKind, workdir: &Path) -> Result<PairDemoReport> {
    let kas_kind = match kind {
        PairDemoKind::Happy => KasDemoKind::Happy,
        PairDemoKind::RefundMaker => KasDemoKind::RefundMaker,
        PairDemoKind::RefundTaker => KasDemoKind::RefundTaker,
    };
    let report = run_local_demo(kas_kind, workdir)?;
    Ok(PairDemoReport {
        pair: SwapPair::KasZkas,
        path: report.path,
        maker_base: report.maker_kas,
        maker_quote: report.maker_zkas,
        taker_base: report.taker_kas,
        taker_quote: report.taker_zkas,
        maker_journal: report.maker_journal,
        taker_journal: report.taker_journal,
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

/// Build a pair-valid placeholder address for offer CLI defaults.
pub fn placeholder_base_address(pair: SwapPair, network: Network) -> String {
    demo_address(pair, network, AddressSide::Base, "aabbccdd")
}

pub fn placeholder_quote_address(network: Network) -> String {
    demo_address(SwapPair::KasZkas, network, AddressSide::Quote, "11223344")
}
