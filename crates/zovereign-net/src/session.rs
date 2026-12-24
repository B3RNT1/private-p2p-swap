//! End-to-end 2-peer swap session over a real local iroh connection.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use iroh::endpoint::{Connection, RecvStream, SendStream};
use iroh::Endpoint;
use zovereign_core::{
    MakerSide, Network, Result, SwapEngine, SwapError, SwapOffer, SwapPair, SwapRole, SwapSession,
    OFFER_VERSION,
};
use zovereign_engines::{demo_password, PairBoard, PairDemoReport, PairEngine, PairLedger};
use zovereign_keystore::{init_keystore, unlock_keystore, KdfParams, PartySecrets};

use crate::endpoint::{bind_local_endpoint, local_endpoint_addr, TRANSPORT_NOTE};
use crate::protocol::{read_message, write_message, SwapMessage, WireLockReceipt, WireSetup, ALPN};
use crate::ticket::PeerTicket;

const BASE_AMOUNT: u64 = 100_000_000;
const QUOTE_AMOUNT: u64 = 50_000_000;
const T_BASE: u64 = 30;
const T_QUOTE: u64 = 90;

#[derive(Clone, Copy, Debug)]
pub enum P2pDemoKind {
    Happy,
    AbortRefund,
}

/// Run a live local 2-peer swap over iroh with relays disabled.
pub async fn run_p2p_demo(
    pair: SwapPair,
    kind: P2pDemoKind,
    workdir: &Path,
) -> Result<PairDemoReport> {
    std::fs::create_dir_all(workdir).map_err(|e| SwapError::Other(e.to_string()))?;
    let maker_dir = workdir.join("maker");
    let taker_dir = workdir.join("taker");
    std::fs::create_dir_all(&maker_dir).map_err(|e| SwapError::Other(e.to_string()))?;
    std::fs::create_dir_all(&taker_dir).map_err(|e| SwapError::Other(e.to_string()))?;

    let maker_ep = bind_local_endpoint().await?;
    let taker_ep = bind_local_endpoint().await?;
    let ticket = PeerTicket {
        pair,
        endpoint: local_endpoint_addr(&maker_ep),
    };

    let maker_task = {
        let maker_ep = maker_ep.clone();
        let maker_dir = maker_dir.clone();
        tokio::spawn(async move { run_maker(pair, kind, &maker_dir, maker_ep).await })
    };
    let taker_report = run_taker(pair, kind, &taker_dir, taker_ep.clone(), ticket).await?;
    let maker_report = maker_task
        .await
        .map_err(|e| SwapError::Other(e.to_string()))??;

    taker_ep.close().await;
    maker_ep.close().await;
    Ok(PairDemoReport {
        pair,
        path: match kind {
            P2pDemoKind::Happy => "p2p-happy".into(),
            P2pDemoKind::AbortRefund => "p2p-abort-refund".into(),
        },
        maker_base: maker_report.maker_base,
        maker_quote: maker_report.maker_quote,
        taker_base: taker_report.taker_base,
        taker_quote: taker_report.taker_quote,
        maker_journal: maker_report.maker_journal,
        taker_journal: taker_report.taker_journal,
    })
}

/// Listen as maker and print a ticket for the taker.
pub async fn listen_as_maker(pair: SwapPair, workdir: &Path) -> Result<PairDemoReport> {
    let endpoint = bind_local_endpoint().await?;
    let ticket = PeerTicket {
        pair,
        endpoint: local_endpoint_addr(&endpoint),
    };
    println!("{TRANSPORT_NOTE}");
    println!("pair: {pair}");
    println!("ticket: {}", ticket.encode()?);
    println!("waiting for taker...");
    let report = run_maker(pair, P2pDemoKind::Happy, workdir, endpoint.clone()).await;
    endpoint.close().await;
    report
}

/// Connect as taker using a maker ticket.
pub async fn connect_as_taker(ticket: &str, workdir: &Path) -> Result<PairDemoReport> {
    let ticket = PeerTicket::decode(ticket)?;
    let endpoint = bind_local_endpoint().await?;
    println!("{TRANSPORT_NOTE}");
    println!("connecting to maker for pair {}", ticket.pair);
    let report = run_taker(
        ticket.pair,
        P2pDemoKind::Happy,
        workdir,
        endpoint.clone(),
        ticket,
    )
    .await;
    endpoint.close().await;
    report
}

async fn run_maker(
    pair: SwapPair,
    kind: P2pDemoKind,
    workdir: &Path,
    endpoint: Endpoint,
) -> Result<PairDemoReport> {
    let mut peer = LocalPeer::bootstrap(pair, SwapRole::Maker, workdir)?;
    let incoming = endpoint
        .accept()
        .await
        .ok_or_else(|| SwapError::Other("maker endpoint closed before accept".into()))?;
    let conn = incoming
        .await
        .map_err(|e| SwapError::Other(e.to_string()))?;
    let (mut send, mut recv) = conn
        .accept_bi()
        .await
        .map_err(|e| SwapError::Other(e.to_string()))?;

    let hello = read_message(&mut recv).await?;
    let offer = match hello {
        SwapMessage::Hello {
            pair: remote_pair,
            role: SwapRole::Taker,
            offer,
        } => {
            if remote_pair != pair {
                return Err(SwapError::Other("taker pair mismatch".into()));
            }
            offer
        }
        other => {
            return Err(SwapError::Other(format!(
                "expected taker hello, got {other:?}"
            )))
        }
    };
    offer.validate()?;
    peer.prepare(&offer)?;

    match read_message(&mut recv).await? {
        SwapMessage::Setup { setup } => {
            peer.counterparty_base = setup.base_address.clone();
            peer.counterparty_quote = setup.quote_address.clone();
            peer.engine.ingest_setup(setup.into())?;
        }
        other => {
            return Err(SwapError::Other(format!(
                "expected taker setup, got {other:?}"
            )))
        }
    }
    peer.engine
        .finish_handshake(peer.session.as_ref().unwrap())?;
    let mut maker_setup = WireSetup::from(peer.engine.public_setup()?);
    maker_setup.refund_adaptor_json = peer.engine.refund_adaptor_json()?;
    write_message(&mut send, &SwapMessage::Setup { setup: maker_setup }).await?;
    write_message(&mut send, &SwapMessage::HandshakeReady).await?;
    match read_message(&mut recv).await? {
        SwapMessage::JournalPersisted => {}
        other => {
            return Err(SwapError::Other(format!(
                "expected taker journal ack, got {other:?}"
            )))
        }
    }
    peer.persist_journal()?;

    let receipt = peer.engine.lock(peer.session.as_mut().unwrap())?;
    let note_hex = peer.engine.quote_note_hex(peer.session.as_ref().unwrap())?;
    write_message(
        &mut send,
        &SwapMessage::QuoteLocked {
            receipt: receipt.into(),
            note_hex,
        },
    )
    .await?;

    match kind {
        P2pDemoKind::Happy => {
            match read_message(&mut recv).await? {
                SwapMessage::BaseLocked {
                    receipt,
                    buy_adaptor_json,
                } => {
                    let lock_id = receipt
                        .kas_lock_id
                        .clone()
                        .unwrap_or_else(|| format!("{}-base", offer.offer_id));
                    peer.engine.observe_remote_base(
                        peer.session.as_mut().unwrap(),
                        &peer.counterparty_base,
                        offer.kas_amount_sompi,
                    )?;
                    let _ = lock_id;
                    peer.engine.set_buy_adaptor_json(&buy_adaptor_json)?;
                }
                other => {
                    return Err(SwapError::Other(format!(
                        "expected base lock, got {other:?}"
                    )))
                }
            }
            peer.engine
                .verify_counterparty(peer.session.as_ref().unwrap())?;
            peer.engine.claim(peer.session.as_mut().unwrap())?;
            write_message(
                &mut send,
                &SwapMessage::BaseClaimed {
                    signature_hex: peer.engine.claim_sig_hex()?,
                },
            )
            .await?;
            match read_message(&mut recv).await? {
                SwapMessage::QuoteClaimed | SwapMessage::Complete => {}
                other => {
                    return Err(SwapError::Other(format!(
                        "expected quote claim, got {other:?}"
                    )))
                }
            }
            write_message(&mut send, &SwapMessage::Complete).await?;
            match read_message(&mut recv).await? {
                SwapMessage::Done => {}
                other => {
                    return Err(SwapError::Other(format!(
                        "expected done ack, got {other:?}"
                    )))
                }
            }
            finish_stream(&mut send, &conn).await?;
            wait_for_peer_close(&mut recv).await;
        }
        P2pDemoKind::AbortRefund => {
            match read_message(&mut recv).await? {
                SwapMessage::Abort { .. } | SwapMessage::BaseLocked { .. } => {}
                other => {
                    return Err(SwapError::Other(format!(
                        "expected abort or base lock, got {other:?}"
                    )))
                }
            }
            peer.ledger.advance_time(T_QUOTE);
            peer.engine.refund(peer.session.as_mut().unwrap())?;
            write_message(
                &mut send,
                &SwapMessage::Refunded {
                    asset: "ZKAS".into(),
                },
            )
            .await?;
            match read_message(&mut recv).await? {
                SwapMessage::Done => {}
                other => {
                    return Err(SwapError::Other(format!(
                        "expected done ack, got {other:?}"
                    )))
                }
            }
            finish_stream(&mut send, &conn).await?;
            wait_for_peer_close(&mut recv).await;
        }
    }

    peer.report(kind)
}

async fn run_taker(
    pair: SwapPair,
    kind: P2pDemoKind,
    workdir: &Path,
    endpoint: Endpoint,
    ticket: PeerTicket,
) -> Result<PairDemoReport> {
    let mut peer = LocalPeer::bootstrap(pair, SwapRole::Taker, workdir)?;
    let conn = endpoint
        .connect(ticket.endpoint, ALPN)
        .await
        .map_err(|e| SwapError::Other(e.to_string()))?;
    let (mut send, mut recv) = conn
        .open_bi()
        .await
        .map_err(|e| SwapError::Other(e.to_string()))?;

    let offer = peer.placeholder_offer()?;
    write_message(
        &mut send,
        &SwapMessage::Hello {
            pair,
            role: SwapRole::Taker,
            offer: offer.clone(),
        },
    )
    .await?;
    peer.prepare(&offer)?;
    write_message(
        &mut send,
        &SwapMessage::Setup {
            setup: WireSetup::from(peer.engine.public_setup()?),
        },
    )
    .await?;

    match read_message(&mut recv).await? {
        SwapMessage::Setup { setup } => {
            if let Some(refund) = setup.refund_adaptor_json.clone() {
                peer.engine.ingest_setup(setup.into())?;
                peer.engine.set_refund_adaptor_json(&refund)?;
            } else {
                peer.engine.ingest_setup(setup.into())?;
            }
        }
        other => {
            return Err(SwapError::Other(format!(
                "expected maker setup, got {other:?}"
            )))
        }
    }
    match read_message(&mut recv).await? {
        SwapMessage::HandshakeReady => {}
        other => {
            return Err(SwapError::Other(format!(
                "expected handshake ready, got {other:?}"
            )))
        }
    }
    peer.engine
        .finish_handshake(peer.session.as_ref().unwrap())?;
    peer.persist_journal()?;
    write_message(&mut send, &SwapMessage::JournalPersisted).await?;

    match read_message(&mut recv).await? {
        SwapMessage::QuoteLocked { receipt, note_hex } => {
            let _ = receipt;
            peer.engine.observe_remote_quote(
                peer.session.as_mut().unwrap(),
                &peer.counterparty_quote,
                offer.zkas_amount_zats,
                &note_hex,
            )?;
        }
        other => {
            return Err(SwapError::Other(format!(
                "expected quote lock, got {other:?}"
            )))
        }
    }

    match kind {
        P2pDemoKind::Happy => {
            peer.engine
                .verify_counterparty(peer.session.as_ref().unwrap())?;
            let receipt = peer.engine.lock(peer.session.as_mut().unwrap())?;
            write_message(
                &mut send,
                &SwapMessage::BaseLocked {
                    receipt: receipt.into(),
                    buy_adaptor_json: peer.engine.buy_adaptor_json()?,
                },
            )
            .await?;
            match read_message(&mut recv).await? {
                SwapMessage::BaseClaimed { signature_hex } => {
                    peer.engine.set_claim_sig_hex(&signature_hex)?;
                    peer.ledger.observe_remote_base(
                        &format!(
                            "{}-{}",
                            offer.offer_id,
                            pair.base_asset().to_ascii_lowercase()
                        ),
                        peer.engine.base_address(),
                        offer.kas_amount_sompi,
                    );
                    // Maker claimed the base lock; credit is simulated by marking claimed locally.
                    let _ = peer.ledger.claim_base(
                        &format!(
                            "{}-{}",
                            offer.offer_id,
                            pair.base_asset().to_ascii_lowercase()
                        ),
                        "maker-claimed",
                    );
                }
                other => {
                    return Err(SwapError::Other(format!(
                        "expected base claim, got {other:?}"
                    )))
                }
            }
            peer.engine.claim(peer.session.as_mut().unwrap())?;
            write_message(&mut send, &SwapMessage::QuoteClaimed).await?;
            match read_message(&mut recv).await? {
                SwapMessage::Complete => {}
                other => {
                    return Err(SwapError::Other(format!(
                        "expected complete, got {other:?}"
                    )))
                }
            }
            write_message(&mut send, &SwapMessage::Done).await?;
            wait_for_peer_close(&mut recv).await;
        }
        P2pDemoKind::AbortRefund => {
            write_message(
                &mut send,
                &SwapMessage::Abort {
                    reason: "taker abort before base lock".into(),
                },
            )
            .await?;
            match read_message(&mut recv).await? {
                SwapMessage::Refunded { .. } => {}
                other => {
                    return Err(SwapError::Other(format!(
                        "expected maker refund, got {other:?}"
                    )))
                }
            }
            write_message(&mut send, &SwapMessage::Done).await?;
            wait_for_peer_close(&mut recv).await;
        }
    }

    finish_stream(&mut send, &conn).await?;
    peer.report(kind)
}

struct LocalPeer {
    pair: SwapPair,
    role: SwapRole,
    engine: PairEngine,
    ledger: PairLedger,
    session: Option<SwapSession>,
    journal: PathBuf,
    counterparty_base: String,
    counterparty_quote: String,
}

impl LocalPeer {
    fn bootstrap(pair: SwapPair, role: SwapRole, workdir: &Path) -> Result<Self> {
        std::fs::create_dir_all(workdir).map_err(|e| SwapError::Other(e.to_string()))?;
        let ks = workdir.join("wallet.keystore.json");
        let journal = workdir.join("swap.journal.json");
        if ks.exists() {
            std::fs::remove_file(&ks).map_err(|e| SwapError::Other(e.to_string()))?;
        }
        init_keystore(zovereign_keystore::InitKeystoreRequest {
            path: &ks,
            password: demo_password(),
            label: match role {
                SwapRole::Maker => "maker",
                SwapRole::Taker => "taker",
            },
            role,
            kdf: KdfParams::for_tests(),
            kas_pubkey_hex: "generated-locally".into(),
            adaptor_commit_hex: "generated-locally".into(),
            secrets: PartySecrets::generate(),
        })
        .map_err(SwapError::from)?;
        let unlocked = unlock_keystore(&ks, demo_password()).map_err(SwapError::from)?;
        let ledger = PairLedger::new();
        let board = Arc::new(Mutex::new(PairBoard::new()));
        let engine = PairEngine::new(
            pair,
            role,
            unlocked.secrets(),
            ledger.clone(),
            board,
            journal.clone(),
            Network::LocalSim,
        )?;
        match role {
            SwapRole::Maker => ledger.credit_quote(engine.quote_address(), QUOTE_AMOUNT),
            SwapRole::Taker => ledger.credit_base(engine.base_address(), BASE_AMOUNT),
        }
        Ok(Self {
            pair,
            role,
            engine,
            ledger,
            session: None,
            journal,
            counterparty_base: String::new(),
            counterparty_quote: String::new(),
        })
    }

    fn placeholder_offer(&self) -> Result<SwapOffer> {
        // Taker hello uses its own addresses as placeholders; maker validates the
        // pair/network and both sides later bind the real maker addresses from setup.
        let offer = SwapOffer {
            version: OFFER_VERSION,
            offer_id: format!("p2p-{}-{}", self.pair.as_str(), unix_now()),
            pair: self.pair,
            network: Network::LocalSim,
            maker_side: MakerSide::SellQuote,
            kas_amount_sompi: BASE_AMOUNT,
            zkas_amount_zats: QUOTE_AMOUNT,
            maker_kas_address: if self.role == SwapRole::Maker {
                self.engine.base_address().to_string()
            } else {
                zovereign_engines::placeholder_base_address(self.pair, Network::LocalSim)
            },
            maker_zkas_address: if self.role == SwapRole::Maker {
                self.engine.quote_address().to_string()
            } else {
                zovereign_engines::placeholder_quote_address(Network::LocalSim)
            },
            t_kas_refund_secs: T_BASE,
            t_zkas_refund_secs: T_QUOTE,
            created_unix: unix_now(),
        };
        offer.validate()?;
        Ok(offer)
    }

    fn prepare(&mut self, offer: &SwapOffer) -> Result<()> {
        let session = self.engine.prepare(offer)?;
        self.session = Some(session);
        Ok(())
    }

    fn persist_journal(&mut self) -> Result<()> {
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| SwapError::Other("session missing".into()))?;
        self.engine.persist_pre_lock_journal(session)
    }

    fn report(&self, kind: P2pDemoKind) -> Result<PairDemoReport> {
        let _ = self.engine.reload_journal()?;
        Ok(PairDemoReport {
            pair: self.pair,
            path: match kind {
                P2pDemoKind::Happy => "p2p-happy".into(),
                P2pDemoKind::AbortRefund => "p2p-abort-refund".into(),
            },
            maker_base: if self.role == SwapRole::Maker {
                self.ledger.base_balance(self.engine.base_address())
            } else {
                0
            },
            maker_quote: if self.role == SwapRole::Maker {
                self.ledger.quote_balance(self.engine.quote_address())
            } else {
                0
            },
            taker_base: if self.role == SwapRole::Taker {
                self.ledger.base_balance(self.engine.base_address())
            } else {
                0
            },
            taker_quote: if self.role == SwapRole::Taker {
                self.ledger.quote_balance(self.engine.quote_address())
            } else {
                0
            },
            maker_journal: if self.role == SwapRole::Maker {
                self.journal.clone()
            } else {
                PathBuf::new()
            },
            taker_journal: if self.role == SwapRole::Taker {
                self.journal.clone()
            } else {
                PathBuf::new()
            },
        })
    }
}

async fn finish_stream(send: &mut SendStream, _conn: &Connection) -> Result<()> {
    send.finish().map_err(|e| SwapError::Other(e.to_string()))?;
    Ok(())
}

async fn wait_for_peer_close(recv: &mut RecvStream) {
    let mut buf = [0u8; 1];
    let _ = tokio::time::timeout(std::time::Duration::from_secs(2), recv.read(&mut buf)).await;
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// Silence unused import warnings if a receipt type is only used in messages.
#[allow(dead_code)]
fn _keep_receipt(receipt: WireLockReceipt) -> WireLockReceipt {
    receipt
}
