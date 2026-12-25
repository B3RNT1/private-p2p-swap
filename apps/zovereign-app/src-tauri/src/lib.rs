//! Zovereign Swap Tauri v2 backend.
//!
//! Desktop and Android share this crate. Swap execution always goes through the
//! real Rust registry, local/simnet engines, encrypted keystores, recovery
//! journals, and `zovereign-net` iroh sessions. Mainnet remains refused.

mod commands;
mod dto;
mod prices;

use commands::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            commands::app_status,
            commands::list_pairs,
            commands::run_local_demo,
            commands::run_p2p_demo,
            commands::start_maker_listen,
            commands::maker_status,
            commands::connect_taker,
            commands::cancel_maker,
            commands::fetch_live_prices,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Zovereign Swap");
}
