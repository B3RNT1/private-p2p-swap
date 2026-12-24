use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use zovereign_core::{AdapterStatus, PairInfo, RecoveryJournal};
use zovereign_engines::{PairDemoReport, INTEGRATION_NOTE, LIVE_RPC_ENABLED};
use zovereign_net::{SessionEvent, APP_TRANSPORT_NOTE};

#[derive(Clone, Debug, Serialize)]
pub struct AppStatusDto {
    pub product: &'static str,
    pub prototype: &'static str,
    pub network_badge: &'static str,
    pub live_rpc_enabled: bool,
    pub integration_note: &'static str,
    pub transport_note: &'static str,
    pub mainnet_refused: bool,
}

impl AppStatusDto {
    pub fn current() -> Self {
        Self {
            product: "Zovereign Swap",
            prototype: "v0.1 unaudited local/simnet/testnet prototype",
            network_badge: "Simnet / Prototype — Mainnet Refused",
            live_rpc_enabled: LIVE_RPC_ENABLED,
            integration_note: INTEGRATION_NOTE,
            transport_note: APP_TRANSPORT_NOTE,
            mainnet_refused: true,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct PairInfoDto {
    pub id: String,
    pub pair: String,
    pub base_asset: String,
    pub quote_asset: String,
    pub construction: String,
    pub network_guardrails: String,
    pub status: String,
    pub live_boundary: String,
}

impl From<PairInfo> for PairInfoDto {
    fn from(info: PairInfo) -> Self {
        Self {
            id: info.id.to_string(),
            pair: info.pair.as_str().to_string(),
            base_asset: info.base_asset.to_string(),
            quote_asset: info.quote_asset.to_string(),
            construction: info.construction.to_string(),
            network_guardrails: info.network_guardrails.to_string(),
            status: match info.status {
                AdapterStatus::LocalSimnetProtocol => info.status.as_str().to_string(),
            },
            live_boundary: info.live_boundary.to_string(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct JournalViewDto {
    pub path: String,
    pub json: String,
    pub state: Option<String>,
    pub role: Option<String>,
    pub swap_id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SwapReportDto {
    pub pair: String,
    pub path: String,
    pub base_asset: String,
    pub quote_asset: String,
    pub maker_base: u64,
    pub maker_quote: u64,
    pub taker_base: u64,
    pub taker_quote: u64,
    pub maker_journal: JournalViewDto,
    pub taker_journal: JournalViewDto,
    pub transitions: Vec<String>,
    pub honesty_note: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct SessionEventDto {
    pub kind: String,
    pub ticket: Option<String>,
    pub pair: Option<String>,
    pub role: Option<String>,
    pub step: Option<String>,
    pub detail: Option<String>,
}

impl From<SessionEvent> for SessionEventDto {
    fn from(event: SessionEvent) -> Self {
        match event {
            SessionEvent::Listening { ticket, pair } => Self {
                kind: "listening".into(),
                ticket: Some(ticket),
                pair: Some(pair),
                role: Some("maker".into()),
                step: Some("listening".into()),
                detail: Some("iroh maker listener is waiting for a taker".into()),
            },
            SessionEvent::Connecting { pair } => Self {
                kind: "connecting".into(),
                ticket: None,
                pair: Some(pair),
                role: Some("taker".into()),
                step: Some("connecting".into()),
                detail: Some("dialing maker over iroh".into()),
            },
            SessionEvent::Step { role, step, detail } => Self {
                kind: "step".into(),
                ticket: None,
                pair: None,
                role: Some(role),
                step: Some(step),
                detail: Some(detail),
            },
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct MakerStatusDto {
    pub active: bool,
    pub ticket: Option<String>,
    pub pair: Option<String>,
    pub path: Option<String>,
    pub events: Vec<SessionEventDto>,
    pub report: Option<SwapReportDto>,
    pub error: Option<String>,
}

pub fn report_to_dto(report: &PairDemoReport, transitions: Vec<String>) -> SwapReportDto {
    SwapReportDto {
        pair: report.pair.as_str().to_string(),
        path: report.path.clone(),
        base_asset: report.pair.base_asset().to_string(),
        quote_asset: report.pair.quote_asset().to_string(),
        maker_base: report.maker_base,
        maker_quote: report.maker_quote,
        taker_base: report.taker_base,
        taker_quote: report.taker_quote,
        maker_journal: journal_view(&report.maker_journal),
        taker_journal: journal_view(&report.taker_journal),
        transitions,
        honesty_note: "Balances and journals come from the local/simnet engine. Live chain RPC is not wired, and mainnet is refused.".into(),
    }
}

pub fn journal_view(path: &Path) -> JournalViewDto {
    if path.as_os_str().is_empty() || !path.exists() {
        return JournalViewDto {
            path: path.display().to_string(),
            json: String::new(),
            state: None,
            role: None,
            swap_id: None,
        };
    }
    match RecoveryJournal::load(path) {
        Ok(mut journal) => {
            journal.local_share_hex = "[redacted-local-recovery-share]".into();
            let json = serde_json::to_string_pretty(&journal)
                .unwrap_or_else(|_| fs::read_to_string(path).unwrap_or_default());
            JournalViewDto {
                path: path.display().to_string(),
                json,
                state: Some(journal.state.as_str().to_string()),
                role: Some(format!("{:?}", journal.role).to_ascii_lowercase()),
                swap_id: Some(journal.swap_id),
            }
        }
        Err(_) => JournalViewDto {
            path: path.display().to_string(),
            json: fs::read_to_string(path).unwrap_or_default(),
            state: None,
            role: None,
            swap_id: None,
        },
    }
}

pub fn work_root(app_data: PathBuf) -> PathBuf {
    app_data.join("zovereign-swap-sessions")
}
