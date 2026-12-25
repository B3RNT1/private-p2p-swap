use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Emitter, Manager, State};
use zovereign_core::SwapPair;
use zovereign_engines::{EngineRegistry, PairDemoKind};
use zovereign_net::{
    connect_as_taker_with, listen_as_maker_with, run_p2p_demo_with, BindMode, P2pDemoKind,
    SessionEvent, SessionHooks, SwapAmounts,
};

use crate::dto::{
    report_to_dto, work_root, AppStatusDto, MakerStatusDto, PairInfoDto, SessionEventDto,
    SwapReportDto,
};
use crate::prices::LivePricesDto;

#[derive(Default)]
pub struct AppState {
    maker: Mutex<MakerRuntime>,
}

#[derive(Default)]
struct MakerRuntime {
    active: bool,
    ticket: Option<String>,
    pair: Option<String>,
    path: Option<String>,
    events: Vec<SessionEventDto>,
    report: Option<SwapReportDto>,
    error: Option<String>,
    cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
}

#[tauri::command]
pub fn app_status() -> AppStatusDto {
    AppStatusDto::current()
}

#[tauri::command]
pub async fn fetch_live_prices() -> Result<LivePricesDto, String> {
    crate::prices::fetch_live_prices().await
}

#[tauri::command]
pub fn list_pairs() -> Vec<PairInfoDto> {
    EngineRegistry::new()
        .pairs()
        .into_iter()
        .map(PairInfoDto::from)
        .collect()
}

#[tauri::command]
pub async fn run_local_demo(
    app: AppHandle,
    pair: String,
    path: String,
) -> Result<SwapReportDto, String> {
    let pair = parse_pair(&pair)?;
    let kind = parse_local_path(&path)?;
    let workdir = session_dir(&app, &format!("local-{}-{}", pair.as_str(), kind.as_str()))?;
    let report = tauri::async_runtime::spawn_blocking(move || {
        EngineRegistry::new().run_demo(pair, kind, &workdir)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    let transitions = local_transitions(kind, pair);
    Ok(report_to_dto(&report, transitions))
}

#[tauri::command]
pub async fn run_p2p_demo(
    app: AppHandle,
    pair: String,
    path: String,
    base_amount: Option<u64>,
    quote_amount: Option<u64>,
) -> Result<SwapReportDto, String> {
    let pair = parse_pair(&pair)?;
    let kind = parse_p2p_path(&path)?;
    let amounts = amounts_from(base_amount, quote_amount)?;
    let workdir = session_dir(&app, &format!("p2p-{}-{}", pair.as_str(), kind.as_str()))?;
    let app_for_events = app.clone();
    let hooks = SessionHooks::new(move |event| {
        let _ = app_for_events.emit("session-event", SessionEventDto::from(event));
    });
    let report = run_p2p_demo_with(pair, kind, &workdir, amounts, BindMode::Loopback, hooks)
        .await
        .map_err(|e| e.to_string())?;
    Ok(report_to_dto(&report, p2p_transitions(kind, pair)))
}

#[tauri::command]
pub async fn start_maker_listen(
    app: AppHandle,
    state: State<'_, AppState>,
    pair: String,
    path: String,
    base_amount: Option<u64>,
    quote_amount: Option<u64>,
) -> Result<MakerStatusDto, String> {
    let pair = parse_pair(&pair)?;
    let kind = parse_p2p_path(&path)?;
    let amounts = amounts_from(base_amount, quote_amount)?;
    {
        let runtime = state.maker.lock().map_err(|e| e.to_string())?;
        if runtime.active {
            return Err("a maker listener is already running".into());
        }
    }

    let workdir = session_dir(&app, &format!("maker-{}-{}", pair.as_str(), kind.as_str()))?;
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let mut runtime = state.maker.lock().map_err(|e| e.to_string())?;
        *runtime = MakerRuntime {
            active: true,
            ticket: None,
            pair: Some(pair.as_str().into()),
            path: Some(kind.as_str().into()),
            events: Vec::new(),
            report: None,
            error: None,
            cancel: Some(cancel.clone()),
        };
    }

    let app_for_task = app.clone();
    tauri::async_runtime::spawn(async move {
        let app_for_events = app_for_task.clone();
        let hooks = SessionHooks::new(move |event: SessionEvent| {
            if let Some(state) = app_for_events.try_state::<AppState>() {
                if let Ok(mut runtime) = state.maker.lock() {
                    if let SessionEvent::Listening { ticket, .. } = &event {
                        runtime.ticket = Some(ticket.clone());
                    }
                    runtime.events.push(SessionEventDto::from(event.clone()));
                }
            }
            let _ = app_for_events.emit("session-event", SessionEventDto::from(event));
        });

        let result =
            listen_as_maker_with(pair, kind, &workdir, amounts, BindMode::Lan, hooks).await;

        if let Some(state) = app_for_task.try_state::<AppState>() {
            if let Ok(mut runtime) = state.maker.lock() {
                runtime.active = false;
                match result {
                    Ok(report) => {
                        runtime.report = Some(report_to_dto(&report, p2p_transitions(kind, pair)));
                    }
                    Err(err) => {
                        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                            runtime.error = Some("maker listener cancelled".into());
                        } else {
                            runtime.error = Some(err.to_string());
                        }
                    }
                }
            }
        }
        let _ = app_for_task.emit("maker-complete", ());
    });

    maker_status(state)
}

#[tauri::command]
pub fn maker_status(state: State<'_, AppState>) -> Result<MakerStatusDto, String> {
    let runtime = state.maker.lock().map_err(|e| e.to_string())?;
    Ok(MakerStatusDto {
        active: runtime.active,
        ticket: runtime.ticket.clone(),
        pair: runtime.pair.clone(),
        path: runtime.path.clone(),
        events: runtime.events.clone(),
        report: runtime.report.clone(),
        error: runtime.error.clone(),
    })
}

#[tauri::command]
pub async fn connect_taker(
    app: AppHandle,
    ticket: String,
    path: String,
    base_amount: Option<u64>,
    quote_amount: Option<u64>,
) -> Result<SwapReportDto, String> {
    let kind = parse_p2p_path(&path)?;
    let amounts = amounts_from(base_amount, quote_amount)?;
    let decoded = zovereign_net::PeerTicket::decode(&ticket).map_err(|e| e.to_string())?;
    let workdir = session_dir(
        &app,
        &format!("taker-{}-{}", decoded.pair.as_str(), kind.as_str()),
    )?;
    let app_for_events = app.clone();
    let hooks = SessionHooks::new(move |event| {
        let _ = app_for_events.emit("session-event", SessionEventDto::from(event));
    });
    let report =
        connect_as_taker_with(ticket.trim(), kind, &workdir, amounts, BindMode::Lan, hooks)
            .await
            .map_err(|e| e.to_string())?;
    Ok(report_to_dto(&report, p2p_transitions(kind, decoded.pair)))
}

#[tauri::command]
pub fn cancel_maker(state: State<'_, AppState>) -> Result<MakerStatusDto, String> {
    let mut runtime = state.maker.lock().map_err(|e| e.to_string())?;
    if let Some(cancel) = &runtime.cancel {
        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    runtime.active = false;
    runtime.error = Some(
        "maker listener marked cancelled; restart the app if the iroh accept is still blocked"
            .into(),
    );
    Ok(MakerStatusDto {
        active: runtime.active,
        ticket: runtime.ticket.clone(),
        pair: runtime.pair.clone(),
        path: runtime.path.clone(),
        events: runtime.events.clone(),
        report: runtime.report.clone(),
        error: runtime.error.clone(),
    })
}

fn parse_pair(pair: &str) -> Result<SwapPair, String> {
    EngineRegistry::new()
        .parse_pair(pair)
        .map_err(|e| e.to_string())
}

fn parse_local_path(path: &str) -> Result<PairDemoKind, String> {
    match path {
        "happy" => Ok(PairDemoKind::Happy),
        "abort" | "refund" | "refund-maker" | "abort-refund" => Ok(PairDemoKind::RefundMaker),
        "refund-taker" => Ok(PairDemoKind::RefundTaker),
        other => Err(format!("local path must be happy or abort, got {other}")),
    }
}

fn parse_p2p_path(path: &str) -> Result<P2pDemoKind, String> {
    match path {
        "happy" => Ok(P2pDemoKind::Happy),
        "abort" | "abort-refund" | "refund" => Ok(P2pDemoKind::AbortRefund),
        other => Err(format!("p2p path must be happy or abort, got {other}")),
    }
}

fn amounts_from(
    base_amount: Option<u64>,
    quote_amount: Option<u64>,
) -> Result<SwapAmounts, String> {
    SwapAmounts {
        base_amount: base_amount.unwrap_or(zovereign_net::DEFAULT_BASE_AMOUNT),
        quote_amount: quote_amount.unwrap_or(zovereign_net::DEFAULT_QUOTE_AMOUNT),
    }
    .validate()
    .map_err(|e| e.to_string())
}

fn session_dir(app: &AppHandle, label: &str) -> Result<PathBuf, String> {
    let root = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())
        .map(work_root)?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = root.join(format!("{label}-{nanos}"));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn local_transitions(kind: PairDemoKind, pair: SwapPair) -> Vec<String> {
    let base = pair.base_asset();
    match kind {
        PairDemoKind::Happy => vec![
            "offered".into(),
            "prepared".into(),
            "journal_persisted".into(),
            "zkas_locked".into(),
            format!("{}_locked", base.to_ascii_lowercase()),
            "counterparty_verified".into(),
            format!("{}_claimed", base.to_ascii_lowercase()),
            "settled".into(),
        ],
        PairDemoKind::RefundMaker => vec![
            "offered".into(),
            "prepared".into(),
            "journal_persisted".into(),
            "zkas_locked".into(),
            format!("{}_locked", base.to_ascii_lowercase()),
            "timeout".into(),
            "refunded".into(),
        ],
        PairDemoKind::RefundTaker => vec![
            "offered".into(),
            "prepared".into(),
            "journal_persisted".into(),
            "zkas_locked".into(),
            "timeout".into(),
            "refunded".into(),
        ],
    }
}

fn p2p_transitions(kind: P2pDemoKind, pair: SwapPair) -> Vec<String> {
    let base = pair.base_asset();
    match kind {
        P2pDemoKind::Happy => vec![
            "listening_or_connecting".into(),
            "prepared".into(),
            "journal_persisted".into(),
            "zkas_locked".into(),
            format!("{}_locked", base.to_ascii_lowercase()),
            format!("{}_claimed", base.to_ascii_lowercase()),
            "settled".into(),
        ],
        P2pDemoKind::AbortRefund => vec![
            "listening_or_connecting".into(),
            "prepared".into(),
            "journal_persisted".into(),
            "zkas_locked".into(),
            "aborted".into(),
            "refunded".into(),
        ],
    }
}
