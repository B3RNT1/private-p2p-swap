use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use zovereign_core::SwapPair;
use zovereign_net::{run_p2p_demo, P2pDemoKind};

fn temp_dir(label: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("zov-p2p-{label}-{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test]
async fn iroh_two_peer_happy_path_kas_zkas() {
    let dir = temp_dir("happy");
    let report = tokio::time::timeout(
        std::time::Duration::from_secs(15),
        run_p2p_demo(SwapPair::KasZkas, P2pDemoKind::Happy, &dir),
    )
    .await
    .expect("p2p happy path timed out")
    .unwrap();
    assert_eq!(report.maker_base, 100_000_000);
    assert_eq!(report.taker_quote, 50_000_000);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn iroh_two_peer_abort_refund_btc_zkas() {
    let dir = temp_dir("abort");
    let report = run_p2p_demo(SwapPair::BtcZkas, P2pDemoKind::AbortRefund, &dir)
        .await
        .unwrap();
    assert_eq!(report.maker_quote, 50_000_000);
    assert_eq!(report.taker_base, 100_000_000);
    let _ = fs::remove_dir_all(&dir);
}
