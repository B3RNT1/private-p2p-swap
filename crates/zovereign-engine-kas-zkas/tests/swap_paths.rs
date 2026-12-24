use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use zovereign_core::{Network, RecoveryJournal, SwapError};
use zovereign_engine_kas_zkas::{run_local_demo, DemoKind};

fn temp_dir(label: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("zov-{label}-{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn happy_path_settles_both_legs() {
    let dir = temp_dir("happy");
    let report = run_local_demo(DemoKind::Happy, &dir).unwrap();
    assert_eq!(report.maker_kas, 100_000_000);
    assert_eq!(report.maker_zkas, 0);
    assert_eq!(report.taker_kas, 0);
    assert_eq!(report.taker_zkas, 50_000_000);
    let maker_journal = RecoveryJournal::load(&report.maker_journal).unwrap();
    assert_eq!(maker_journal.network, Network::LocalSim);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn refund_taker_returns_zkas_when_taker_stalls() {
    let dir = temp_dir("refund-taker");
    let report = run_local_demo(DemoKind::RefundTaker, &dir).unwrap();
    assert_eq!(report.maker_kas, 0);
    assert_eq!(report.maker_zkas, 50_000_000);
    assert_eq!(report.taker_kas, 100_000_000);
    assert_eq!(report.taker_zkas, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn refund_maker_returns_both_legs_when_maker_stalls() {
    let dir = temp_dir("refund-maker");
    let report = run_local_demo(DemoKind::RefundMaker, &dir).unwrap();
    assert_eq!(report.maker_kas, 0);
    assert_eq!(report.maker_zkas, 50_000_000);
    assert_eq!(report.taker_kas, 100_000_000);
    assert_eq!(report.taker_zkas, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn recovery_journal_reloads_after_prepare() {
    let dir = temp_dir("journal");
    let report = run_local_demo(DemoKind::Happy, &dir).unwrap();
    let loaded = RecoveryJournal::load(&report.taker_journal).unwrap();
    assert!(!loaded.local_share_hex.is_empty());
    assert_eq!(loaded.role, zovereign_core::SwapRole::Taker);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mainnet_offer_network_is_refused() {
    let err = Network::parse("mainnet").unwrap_err();
    assert!(matches!(err, SwapError::MainnetRefused(_)));
}
