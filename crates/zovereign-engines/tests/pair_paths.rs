use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use zovereign_core::{
    validate_pair_address, AddressSide, MakerSide, Network, SwapError, SwapOffer, SwapPair,
    OFFER_VERSION,
};
use zovereign_engines::{run_pair_demo, sample_mainnet_address, EngineRegistry, PairDemoKind};

fn temp_dir(label: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("zov-pair-{label}-{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn registry_lists_six_pairs() {
    let registry = EngineRegistry::new();
    let ids: Vec<_> = registry.pairs().into_iter().map(|p| p.id).collect();
    assert_eq!(
        ids,
        vec![
            "kas-zkas",
            "btc-zkas",
            "xmr-zkas",
            "zec-zkas",
            "zmr-zkas",
            "usdt-zkas"
        ]
    );
}

#[test]
fn every_pair_happy_and_refund_paths() {
    for pair in SwapPair::ALL {
        let happy_dir = temp_dir(&format!("{pair}-happy"));
        let happy = run_pair_demo(pair, PairDemoKind::Happy, &happy_dir).unwrap();
        assert_eq!(happy.maker_base, 100_000_000, "{pair} maker base");
        assert_eq!(happy.maker_quote, 0, "{pair} maker quote");
        assert_eq!(happy.taker_base, 0, "{pair} taker base");
        assert_eq!(happy.taker_quote, 50_000_000, "{pair} taker quote");
        let _ = fs::remove_dir_all(&happy_dir);

        let refund_taker_dir = temp_dir(&format!("{pair}-refund-taker"));
        let refund_taker =
            run_pair_demo(pair, PairDemoKind::RefundTaker, &refund_taker_dir).unwrap();
        assert_eq!(
            refund_taker.maker_quote, 50_000_000,
            "{pair} taker-stall quote"
        );
        assert_eq!(
            refund_taker.taker_base, 100_000_000,
            "{pair} taker-stall base"
        );
        let _ = fs::remove_dir_all(&refund_taker_dir);

        let refund_maker_dir = temp_dir(&format!("{pair}-refund-maker"));
        let refund_maker =
            run_pair_demo(pair, PairDemoKind::RefundMaker, &refund_maker_dir).unwrap();
        assert_eq!(
            refund_maker.maker_quote, 50_000_000,
            "{pair} maker-stall quote"
        );
        assert_eq!(
            refund_maker.taker_base, 100_000_000,
            "{pair} maker-stall base"
        );
        let _ = fs::remove_dir_all(&refund_maker_dir);
    }
}

#[test]
fn every_pair_rejects_mainnet_addresses() {
    for pair in SwapPair::ALL {
        let err = validate_pair_address(
            pair,
            Network::Testnet,
            sample_mainnet_address(pair),
            AddressSide::Base,
        )
        .unwrap_err();
        assert!(
            matches!(
                err,
                SwapError::MainnetRefused(_) | SwapError::InvalidAddress { .. }
            ),
            "{pair} should refuse mainnet base address, got {err}"
        );

        let mut offer = SwapOffer {
            version: OFFER_VERSION,
            offer_id: format!("mainnet-{pair}"),
            pair,
            network: Network::Testnet,
            maker_side: MakerSide::SellQuote,
            kas_amount_sompi: 1,
            zkas_amount_zats: 1,
            maker_kas_address: sample_mainnet_address(pair).into(),
            maker_zkas_address: "zkastest:abcd".into(),
            t_kas_refund_secs: 10,
            t_zkas_refund_secs: 20,
            created_unix: 1,
        };
        assert!(
            offer.validate().is_err(),
            "{pair} offer must refuse mainnet"
        );
        offer.maker_kas_address =
            zovereign_engines::placeholder_base_address(pair, Network::Testnet);
        offer.maker_zkas_address =
            "zkas:pxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx".into();
        assert!(
            offer.validate().is_err(),
            "{pair} offer must refuse mainnet ZKAS"
        );
    }
}
