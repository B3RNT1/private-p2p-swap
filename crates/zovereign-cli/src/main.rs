//! Zovereign Swap v0.1 CLI.
//!
//! Testnet / simnet / local-simulation only. Mainnet networks and mainnet
//! address prefixes are refused. Private keys are never accepted as CLI hex.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::{Parser, Subcommand};
use zovereign_core::{MakerSide, Network, SwapOffer, SwapPair, SwapRole, OFFER_VERSION};
use zovereign_engines::{
    format_pair_table, placeholder_base_address, placeholder_quote_address, run_pair_demo,
    EngineRegistry, PairDemoKind, INTEGRATION_NOTE,
};
use zovereign_keystore::{
    init_keystore, keystore_info, unlock_keystore, InitKeystoreRequest, KdfParams, PartySecrets,
};
use zovereign_net::{connect_as_taker, listen_as_maker, run_p2p_demo, P2pDemoKind, TRANSPORT_NOTE};

const DEFAULT_PASSWORD_ENV: &str = "ZOVEREIGN_KEYSTORE_PASSWORD";

#[derive(Parser, Debug)]
#[command(
    name = "zovereign",
    about = "Zovereign Swap v0.1 local/simnet prototype (mainnet refused)",
    long_about = "Unaudited testnet/simnet/local-simulation prototype. Never use with mainnet funds."
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Create or inspect an encrypted local keystore.
    Keystore {
        #[command(subcommand)]
        command: KeystoreCmd,
    },
    /// Create or inspect a swap offer blob.
    Offer {
        #[command(subcommand)]
        command: OfferCmd,
    },
    /// List supported pairs, guardrails, and adapter status.
    Pairs {
        #[command(subcommand)]
        command: PairsCmd,
    },
    /// Run a local 2-peer maker↔taker demonstration.
    Demo {
        #[command(subcommand)]
        command: DemoCmd,
    },
    /// Real 2-peer iroh listen/connect commands.
    Peer {
        #[command(subcommand)]
        command: PeerCmd,
    },
}

#[derive(Subcommand, Debug)]
enum KeystoreCmd {
    /// Create an encrypted keystore. Password comes from the environment, never a raw key.
    Init {
        #[arg(long, default_value = "data/wallet.keystore.json")]
        path: PathBuf,
        #[arg(long, default_value = "default")]
        label: String,
        #[arg(long, default_value = "maker")]
        role: String,
        #[arg(long, default_value = DEFAULT_PASSWORD_ENV)]
        password_env: String,
    },
    /// Unlock a keystore and print public metadata only.
    Info {
        #[arg(long, default_value = "data/wallet.keystore.json")]
        path: PathBuf,
        #[arg(long, default_value = DEFAULT_PASSWORD_ENV)]
        password_env: String,
    },
}

#[derive(Subcommand, Debug)]
enum OfferCmd {
    /// Create a JSON + bech32 offer for a supported pair.
    Create {
        #[arg(long, default_value = "kas-zkas")]
        pair: String,
        #[arg(long, default_value = "local_sim")]
        network: String,
        #[arg(long, default_value_t = 100_000_000)]
        base_amount: u64,
        #[arg(long, default_value_t = 50_000_000)]
        quote_amount: u64,
        #[arg(long, alias = "kas-amount-sompi")]
        kas_amount_sompi: Option<u64>,
        #[arg(long, alias = "zkas-amount-zats")]
        zkas_amount_zats: Option<u64>,
        #[arg(long, alias = "maker-kas-address")]
        maker_base_address: Option<String>,
        #[arg(long, alias = "maker-zkas-address")]
        maker_quote_address: Option<String>,
        #[arg(long, default_value_t = 30)]
        t_base_refund_secs: u64,
        #[arg(long, default_value_t = 90)]
        t_quote_refund_secs: u64,
        #[arg(long, alias = "t-kas-refund-secs")]
        t_kas_refund_secs: Option<u64>,
        #[arg(long, alias = "t-zkas-refund-secs")]
        t_zkas_refund_secs: Option<u64>,
        #[arg(long, default_value = "data/offer.json")]
        out: PathBuf,
    },
    /// Inspect a JSON file, JSON string, or `zovoffer1...` blob.
    Inspect {
        #[arg(long)]
        input: String,
    },
}

#[derive(Subcommand, Debug)]
enum PairsCmd {
    /// Show supported pairs, network guardrails, and adapter status.
    List,
}

#[derive(Subcommand, Debug)]
enum DemoCmd {
    /// End-to-end maker↔taker settlement.
    Happy {
        #[arg(long, default_value = "kas-zkas")]
        pair: String,
        #[arg(long, default_value = "data/demo-happy")]
        workdir: PathBuf,
    },
    /// Maker stalls after both locks; taker refunds the base leg and maker reclaims ZKAS.
    RefundMaker {
        #[arg(long, default_value = "kas-zkas")]
        pair: String,
        #[arg(long, default_value = "data/demo-refund-maker")]
        workdir: PathBuf,
    },
    /// Taker stalls after the ZKAS lock; maker refunds ZKAS after timeout.
    RefundTaker {
        #[arg(long, default_value = "kas-zkas")]
        pair: String,
        #[arg(long, default_value = "data/demo-refund-taker")]
        workdir: PathBuf,
    },
    /// Show supported pairs, network guardrails, and adapter status.
    Pairs,
    /// Run a live local 2-peer swap over iroh with relays disabled.
    P2p {
        #[arg(long, default_value = "kas-zkas")]
        pair: String,
        #[arg(long, default_value = "data/demo-p2p")]
        workdir: PathBuf,
        #[arg(long, default_value = "happy")]
        path: String,
    },
}

#[derive(Subcommand, Debug)]
enum PeerCmd {
    /// Listen as maker and print an iroh ticket.
    Listen {
        #[arg(long, default_value = "kas-zkas")]
        pair: String,
        #[arg(long, default_value = "data/peer-maker")]
        workdir: PathBuf,
    },
    /// Connect as taker using a maker ticket.
    Connect {
        #[arg(long)]
        ticket: String,
        #[arg(long, default_value = "data/peer-taker")]
        workdir: PathBuf,
    },
}

fn main() -> ExitCode {
    if let Err(err) = run() {
        eprintln!("error: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run() -> Result<(), String> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Keystore { command } => match command {
            KeystoreCmd::Init {
                path,
                label,
                role,
                password_env,
            } => keystore_init(&path, &label, &role, &password_env),
            KeystoreCmd::Info { path, password_env } => keystore_show(&path, &password_env),
        },
        Commands::Offer { command } => match command {
            OfferCmd::Create {
                pair,
                network,
                base_amount,
                quote_amount,
                kas_amount_sompi,
                zkas_amount_zats,
                maker_base_address,
                maker_quote_address,
                t_base_refund_secs,
                t_quote_refund_secs,
                t_kas_refund_secs,
                t_zkas_refund_secs,
                out,
            } => offer_create(CreateOfferArgs {
                pair: &pair,
                network: &network,
                base_amount: kas_amount_sompi.unwrap_or(base_amount),
                quote_amount: zkas_amount_zats.unwrap_or(quote_amount),
                maker_base_address,
                maker_quote_address,
                t_base_refund_secs: t_kas_refund_secs.unwrap_or(t_base_refund_secs),
                t_quote_refund_secs: t_zkas_refund_secs.unwrap_or(t_quote_refund_secs),
                out: &out,
            }),
            OfferCmd::Inspect { input } => offer_inspect(&input),
        },
        Commands::Pairs { command } => match command {
            PairsCmd::List => pairs_list(),
        },
        Commands::Demo { command } => match command {
            DemoCmd::Happy { pair, workdir } => demo(&pair, PairDemoKind::Happy, &workdir),
            DemoCmd::RefundMaker { pair, workdir } => {
                demo(&pair, PairDemoKind::RefundMaker, &workdir)
            }
            DemoCmd::RefundTaker { pair, workdir } => {
                demo(&pair, PairDemoKind::RefundTaker, &workdir)
            }
            DemoCmd::Pairs => pairs_list(),
            DemoCmd::P2p {
                pair,
                workdir,
                path,
            } => demo_p2p(&pair, &path, &workdir),
        },
        Commands::Peer { command } => match command {
            PeerCmd::Listen { pair, workdir } => peer_listen(&pair, &workdir),
            PeerCmd::Connect { ticket, workdir } => peer_connect(&ticket, &workdir),
        },
    }
}

fn password_from_env(var: &str) -> Result<String, String> {
    env::var(var).map_err(|_| {
        format!("set {var} to the keystore password; raw private keys are not accepted")
    })
}

fn parse_role(role: &str) -> Result<SwapRole, String> {
    match role.to_ascii_lowercase().as_str() {
        "maker" => Ok(SwapRole::Maker),
        "taker" => Ok(SwapRole::Taker),
        other => Err(format!("role must be maker or taker, got {other}")),
    }
}

fn parse_pair(pair: &str) -> Result<SwapPair, String> {
    SwapPair::parse(pair).map_err(|e| e.to_string())
}

fn keystore_init(path: &Path, label: &str, role: &str, password_env: &str) -> Result<(), String> {
    let password = password_from_env(password_env)?;
    let role = parse_role(role)?;
    let secrets = PartySecrets::generate();
    let info = init_keystore(InitKeystoreRequest {
        path,
        password: &password,
        label,
        role,
        kdf: KdfParams::interactive(),
        kas_pubkey_hex: "generated-locally".into(),
        adaptor_commit_hex: "generated-locally".into(),
        secrets,
    })
    .map_err(|e| e.to_string())?;
    println!("created encrypted keystore at {}", path.display());
    println!("label: {}", info.label);
    println!("role: {:?}", info.role);
    println!("kdf: argon2id");
    println!("cipher: chacha20poly1305");
    Ok(())
}

fn keystore_show(path: &Path, password_env: &str) -> Result<(), String> {
    let password = password_from_env(password_env)?;
    let info = keystore_info(path, &password).map_err(|e| e.to_string())?;
    let _unlocked = unlock_keystore(path, &password).map_err(|e| e.to_string())?;
    println!("keystore: {}", path.display());
    println!("version: {}", info.version);
    println!("label: {}", info.label);
    println!("role: {:?}", info.role);
    println!("status: unlocked");
    Ok(())
}

struct CreateOfferArgs<'a> {
    pair: &'a str,
    network: &'a str,
    base_amount: u64,
    quote_amount: u64,
    maker_base_address: Option<String>,
    maker_quote_address: Option<String>,
    t_base_refund_secs: u64,
    t_quote_refund_secs: u64,
    out: &'a Path,
}

fn offer_create(args: CreateOfferArgs<'_>) -> Result<(), String> {
    let pair = parse_pair(args.pair)?;
    let network = Network::parse(args.network).map_err(|e| e.to_string())?;
    let maker_base = args
        .maker_base_address
        .unwrap_or_else(|| placeholder_base_address(pair, network));
    let maker_quote = args
        .maker_quote_address
        .unwrap_or_else(|| placeholder_quote_address(network));
    let offer = SwapOffer {
        version: OFFER_VERSION,
        offer_id: format!("offer-{}", unix_now()),
        pair,
        network,
        maker_side: MakerSide::SellQuote,
        kas_amount_sompi: args.base_amount,
        zkas_amount_zats: args.quote_amount,
        maker_kas_address: maker_base,
        maker_zkas_address: maker_quote,
        t_kas_refund_secs: args.t_base_refund_secs,
        t_zkas_refund_secs: args.t_quote_refund_secs,
        created_unix: unix_now(),
    };
    offer.validate().map_err(|e| e.to_string())?;
    if let Some(parent) = args.out.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = offer.to_json().map_err(|e| e.to_string())?;
    fs::write(args.out, json).map_err(|e| e.to_string())?;
    println!("wrote {}", args.out.display());
    println!("{}", offer.to_bech32().map_err(|e| e.to_string())?);
    Ok(())
}

fn offer_inspect(input: &str) -> Result<(), String> {
    let blob = if Path::new(input).exists() {
        fs::read_to_string(input).map_err(|e| e.to_string())?
    } else {
        input.to_string()
    };
    let offer = SwapOffer::parse_blob(&blob).map_err(|e| e.to_string())?;
    println!("{}", offer.to_json().map_err(|e| e.to_string())?);
    println!("bech32: {}", offer.to_bech32().map_err(|e| e.to_string())?);
    Ok(())
}

fn pairs_list() -> Result<(), String> {
    println!("Zovereign Swap supported pairs (local/simnet/testnet only)");
    println!("{INTEGRATION_NOTE}");
    print!("{}", format_pair_table(&EngineRegistry::new()));
    Ok(())
}

fn demo(pair: &str, kind: PairDemoKind, workdir: &Path) -> Result<(), String> {
    let pair = parse_pair(pair)?;
    println!("Zovereign Swap v0.1 local simulation");
    println!("{INTEGRATION_NOTE}");
    println!("pair: {pair}");
    println!("workdir: {}", workdir.display());
    let report = run_pair_demo(pair, kind, workdir).map_err(|e| e.to_string())?;
    print_pair_report(&report);
    match kind {
        PairDemoKind::Happy => {
            if report.maker_base == 0 || report.taker_quote == 0 {
                return Err("happy path did not settle both legs".into());
            }
            println!("happy path settled");
        }
        PairDemoKind::RefundMaker | PairDemoKind::RefundTaker => {
            if report.maker_quote == 0 || report.taker_base == 0 {
                return Err("refund path did not return funds to the original holders".into());
            }
            println!("timeout refund completed");
        }
    }
    Ok(())
}

fn demo_p2p(pair: &str, path: &str, workdir: &Path) -> Result<(), String> {
    let pair = parse_pair(pair)?;
    let kind = match path {
        "happy" => P2pDemoKind::Happy,
        "abort" | "abort-refund" | "refund" => P2pDemoKind::AbortRefund,
        other => {
            return Err(format!(
                "demo p2p --path must be happy or abort, got {other}"
            ))
        }
    };
    println!("Zovereign Swap v0.1 live 2-peer iroh demo");
    println!("{TRANSPORT_NOTE}");
    println!("{INTEGRATION_NOTE}");
    println!("pair: {pair}");
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    let report = runtime
        .block_on(run_p2p_demo(pair, kind, workdir))
        .map_err(|e| e.to_string())?;
    print_pair_report(&report);
    match kind {
        P2pDemoKind::Happy => {
            if report.maker_base == 0 || report.taker_quote == 0 {
                return Err("p2p happy path did not settle both legs".into());
            }
            println!("p2p happy path settled");
        }
        P2pDemoKind::AbortRefund => {
            if report.maker_quote == 0 || report.taker_base == 0 {
                return Err("p2p abort path did not return funds".into());
            }
            println!("p2p abort/refund completed");
        }
    }
    Ok(())
}

fn peer_listen(pair: &str, workdir: &Path) -> Result<(), String> {
    let pair = parse_pair(pair)?;
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    let report = runtime
        .block_on(listen_as_maker(pair, workdir))
        .map_err(|e| e.to_string())?;
    print_pair_report(&report);
    println!("maker peer session completed");
    Ok(())
}

fn peer_connect(ticket: &str, workdir: &Path) -> Result<(), String> {
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    let report = runtime
        .block_on(connect_as_taker(ticket, workdir))
        .map_err(|e| e.to_string())?;
    print_pair_report(&report);
    println!("taker peer session completed");
    Ok(())
}

fn print_pair_report(report: &zovereign_engines::PairDemoReport) {
    println!("path: {}", report.path);
    println!("pair: {}", report.pair);
    println!(
        "maker {} balance: {}",
        report.pair.base_asset(),
        report.maker_base
    );
    println!("maker ZKAS balance: {}", report.maker_quote);
    println!(
        "taker {} balance: {}",
        report.pair.base_asset(),
        report.taker_base
    );
    println!("taker ZKAS balance: {}", report.taker_quote);
    println!("maker journal: {}", report.maker_journal.display());
    println!("taker journal: {}", report.taker_journal.display());
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
