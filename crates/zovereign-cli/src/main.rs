//! Zovereign Swap v0.1 CLI.
//!
//! Testnet / simnet / local-simulation only. Mainnet networks and `kaspa:` /
//! `zkas:` addresses are refused. Private keys are never accepted as CLI hex.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::{Parser, Subcommand};
use zovereign_core::{MakerSide, Network, SwapOffer, SwapRole, OFFER_VERSION};
use zovereign_engine_kas_zkas::{run_local_demo, DemoKind, INTEGRATION_NOTE};
use zovereign_keystore::{
    init_keystore, keystore_info, unlock_keystore, InitKeystoreRequest, KdfParams, PartySecrets,
};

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
    /// Create or inspect a KAS↔ZKAS offer blob.
    Offer {
        #[command(subcommand)]
        command: OfferCmd,
    },
    /// Run a local 2-peer maker↔taker demonstration.
    Demo {
        #[command(subcommand)]
        command: DemoCmd,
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
    /// Create a JSON + bech32 offer for LocalSim/Testnet/Simnet.
    Create {
        #[arg(long, default_value = "local_sim")]
        network: String,
        #[arg(long, default_value_t = 100_000_000)]
        kas_amount_sompi: u64,
        #[arg(long, default_value_t = 50_000_000)]
        zkas_amount_zats: u64,
        #[arg(long)]
        maker_kas_address: String,
        #[arg(long)]
        maker_zkas_address: String,
        #[arg(long, default_value_t = 30)]
        t_kas_refund_secs: u64,
        #[arg(long, default_value_t = 90)]
        t_zkas_refund_secs: u64,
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
enum DemoCmd {
    /// End-to-end maker↔taker settlement.
    Happy {
        #[arg(long, default_value = "data/demo-happy")]
        workdir: PathBuf,
    },
    /// Maker stalls after both locks; taker refunds KAS and maker reclaims ZKAS.
    RefundMaker {
        #[arg(long, default_value = "data/demo-refund-maker")]
        workdir: PathBuf,
    },
    /// Taker stalls after the ZKAS lock; maker refunds ZKAS after timeout.
    RefundTaker {
        #[arg(long, default_value = "data/demo-refund-taker")]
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
                network,
                kas_amount_sompi,
                zkas_amount_zats,
                maker_kas_address,
                maker_zkas_address,
                t_kas_refund_secs,
                t_zkas_refund_secs,
                out,
            } => offer_create(CreateOfferArgs {
                network: &network,
                kas_amount_sompi,
                zkas_amount_zats,
                maker_kas_address,
                maker_zkas_address,
                t_kas_refund_secs,
                t_zkas_refund_secs,
                out: &out,
            }),
            OfferCmd::Inspect { input } => offer_inspect(&input),
        },
        Commands::Demo { command } => match command {
            DemoCmd::Happy { workdir } => demo(DemoKind::Happy, &workdir),
            DemoCmd::RefundMaker { workdir } => demo(DemoKind::RefundMaker, &workdir),
            DemoCmd::RefundTaker { workdir } => demo(DemoKind::RefundTaker, &workdir),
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
    network: &'a str,
    kas_amount_sompi: u64,
    zkas_amount_zats: u64,
    maker_kas_address: String,
    maker_zkas_address: String,
    t_kas_refund_secs: u64,
    t_zkas_refund_secs: u64,
    out: &'a Path,
}

fn offer_create(args: CreateOfferArgs<'_>) -> Result<(), String> {
    let CreateOfferArgs {
        network,
        kas_amount_sompi,
        zkas_amount_zats,
        maker_kas_address,
        maker_zkas_address,
        t_kas_refund_secs,
        t_zkas_refund_secs,
        out,
    } = args;
    let network = Network::parse(network).map_err(|e| e.to_string())?;
    let offer = SwapOffer {
        version: OFFER_VERSION,
        offer_id: format!("offer-{}", unix_now()),
        network,
        maker_side: MakerSide::SellZkas,
        kas_amount_sompi,
        zkas_amount_zats,
        maker_kas_address,
        maker_zkas_address,
        t_kas_refund_secs,
        t_zkas_refund_secs,
        created_unix: unix_now(),
    };
    offer.validate().map_err(|e| e.to_string())?;
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = offer.to_json().map_err(|e| e.to_string())?;
    fs::write(out, json).map_err(|e| e.to_string())?;
    println!("wrote {}", out.display());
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

fn demo(kind: DemoKind, workdir: &Path) -> Result<(), String> {
    println!("Zovereign Swap v0.1 local simulation");
    println!("{INTEGRATION_NOTE}");
    println!("workdir: {}", workdir.display());
    let report = run_local_demo(kind, workdir).map_err(|e| e.to_string())?;
    println!("path: {}", report.path);
    println!("maker KAS balance: {}", report.maker_kas);
    println!("maker ZKAS balance: {}", report.maker_zkas);
    println!("taker KAS balance: {}", report.taker_kas);
    println!("taker ZKAS balance: {}", report.taker_zkas);
    println!("maker journal: {}", report.maker_journal.display());
    println!("taker journal: {}", report.taker_journal.display());
    match kind {
        DemoKind::Happy => {
            if report.maker_kas == 0 || report.taker_zkas == 0 {
                return Err("happy path did not settle both legs".into());
            }
            println!("happy path settled");
        }
        DemoKind::RefundMaker | DemoKind::RefundTaker => {
            if report.maker_zkas == 0 || report.taker_kas == 0 {
                return Err("refund path did not return funds to the original holders".into());
            }
            println!("timeout refund completed");
        }
    }
    Ok(())
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
