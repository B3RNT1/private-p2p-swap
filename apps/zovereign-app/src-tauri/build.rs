fn main() {
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "app_status",
            "list_pairs",
            "run_local_demo",
            "run_p2p_demo",
            "start_maker_listen",
            "maker_status",
            "connect_taker",
            "cancel_maker",
            "fetch_live_prices",
        ]),
    ))
    .expect("failed to run tauri-build");
}
