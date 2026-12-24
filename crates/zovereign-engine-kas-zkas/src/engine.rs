//! KAS↔ZKAS [`SwapEngine`] adapter for local/simnet execution.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use secp256k1::{PublicKey, Secp256k1, SecretKey};
use sha2::{Digest, Sha256};
use zovereign_core::{
    validate_address, AddressKind, ClaimReceipt, LockReceipt, RecoveryJournal, RefundReceipt,
    Result, SwapEngine, SwapError, SwapOffer, SwapRole, SwapSession, SwapState,
    JOURNAL_SCHEMA_VERSION,
};
use zovereign_keystore::PartySecrets;

use crate::adaptor::{
    complete_adaptor, encrypt_adaptor, recover_adaptor_secret, verify_adaptor, verify_bip340,
    xonly_from_secret, AdaptorSignature,
};
use crate::ledger::LocalSimLedger;
use crate::pallas_lock::{
    lock_from_points, parse_point, point_hex, share_point, spend_with_shares,
};
use crate::scalar::SwapScalar;

/// Public handshake material exchanged before any funds are locked.
#[derive(Clone, Debug)]
pub struct PublicSetup {
    pub role: SwapRole,
    pub kas_address: String,
    pub zkas_address: String,
    pub kas_xonly_hex: String,
    pub adaptor_secp_hex: String,
    pub adaptor_pallas_hex: String,
}

/// Shared off-chain swap board for adaptor material and published signatures.
#[derive(Debug, Default)]
pub struct SwapBoard {
    pub maker: Option<PublicSetup>,
    pub taker: Option<PublicSetup>,
    pub buy_adaptor: Option<AdaptorSignature>,
    pub refund_adaptor: Option<AdaptorSignature>,
    pub kas_claim_sig: Option<[u8; 64]>,
    pub kas_refund_sig: Option<[u8; 64]>,
    pub zkas_refund_ready: bool,
    pub escrow_confirmed: bool,
}

impl SwapBoard {
    pub fn new() -> Self {
        Self::default()
    }
}

/// Local/simnet KAS↔ZKAS engine for one peer.
pub struct KasZkasEngine {
    role: SwapRole,
    ledger: LocalSimLedger,
    board: Arc<Mutex<SwapBoard>>,
    journal_path: PathBuf,
    kas_spend: SecretKey,
    adaptor_share: SwapScalar,
    kas_address: String,
    zkas_address: String,
}

impl KasZkasEngine {
    pub fn new(
        role: SwapRole,
        secrets: &PartySecrets,
        ledger: LocalSimLedger,
        board: Arc<Mutex<SwapBoard>>,
        journal_path: PathBuf,
        network: zovereign_core::Network,
    ) -> Result<Self> {
        let kas_spend = scalar_from_keystore(secrets.kas_spend_key())?.to_secp_secret()?;
        let adaptor_share = scalar_from_keystore(secrets.adaptor_share())?;
        let secp = Secp256k1::new();
        let xonly = kas_spend.x_only_public_key(&secp).0.serialize();
        let kas_address = format!("{}:{}", network.kas_hrp(), hex::encode(&xonly[..16]));
        let pallas = share_point(&adaptor_share)?;
        let zkas_address = format!("{}:{}", network.zkas_hrp(), &point_hex(&pallas)[..32]);
        validate_address(network, &kas_address, AddressKind::Kas)?;
        validate_address(network, &zkas_address, AddressKind::Zkas)?;
        Ok(Self {
            role,
            ledger,
            board,
            journal_path,
            kas_spend,
            adaptor_share,
            kas_address,
            zkas_address,
        })
    }

    pub fn role(&self) -> SwapRole {
        self.role
    }

    pub fn kas_address(&self) -> &str {
        &self.kas_address
    }

    pub fn zkas_address(&self) -> &str {
        &self.zkas_address
    }

    pub fn journal_path(&self) -> &Path {
        &self.journal_path
    }

    pub fn public_setup(&self) -> Result<PublicSetup> {
        let secp_pk = self.adaptor_share.to_secp_pubkey()?;
        let pallas_pk = share_point(&self.adaptor_share)?;
        let xonly = xonly_from_secret(&self.kas_spend);
        Ok(PublicSetup {
            role: self.role,
            kas_address: self.kas_address.clone(),
            zkas_address: self.zkas_address.clone(),
            kas_xonly_hex: hex::encode(xonly.serialize()),
            adaptor_secp_hex: hex::encode(secp_pk.serialize()),
            adaptor_pallas_hex: point_hex(&pallas_pk),
        })
    }

    pub fn publish_setup(&self) -> Result<()> {
        let setup = self.public_setup()?;
        let mut board = self.board.lock().map_err(mutex_err)?;
        match self.role {
            SwapRole::Maker => board.maker = Some(setup),
            SwapRole::Taker => board.taker = Some(setup),
        }
        Ok(())
    }

    /// Finish the off-chain handshake: verify shares and pre-sign the refund adaptor.
    pub fn finish_handshake(&self, session: &SwapSession) -> Result<()> {
        if session.state != SwapState::Prepared {
            return Err(SwapError::IllegalTransition {
                from: session.state.to_string(),
                action: "handshake".into(),
            });
        }
        let (maker, taker) = setups(&self.board)?;
        verify_setup_points(&maker)?;
        verify_setup_points(&taker)?;
        let _note = lock_from_points(
            &parse_point(&maker.adaptor_pallas_hex)?,
            &parse_point(&taker.adaptor_pallas_hex)?,
        )?;

        if self.role == SwapRole::Maker {
            let refund_sighash = sighash(
                b"TX_REFUND",
                &session.offer.offer_id,
                session.offer.kas_amount_sompi,
            );
            let taker_adaptor = parse_secp_pubkey(&taker.adaptor_secp_hex)?;
            let adaptor = encrypt_adaptor(&self.kas_spend, &taker_adaptor, &refund_sighash)?;
            verify_adaptor(
                &adaptor,
                &xonly_from_secret(&self.kas_spend),
                &taker_adaptor,
                &refund_sighash,
            )?;
            let mut board = self.board.lock().map_err(mutex_err)?;
            board.refund_adaptor = Some(adaptor);
            board.zkas_refund_ready = true;
        }
        Ok(())
    }

    pub fn persist_pre_lock_journal(&self, session: &mut SwapSession) -> Result<()> {
        if session.state != SwapState::Prepared {
            return Err(SwapError::IllegalTransition {
                from: session.state.to_string(),
                action: "persist_journal".into(),
            });
        }
        let (counterparty_adaptor_hex, refund_adaptor_hex) = {
            let board = self.board.lock().map_err(mutex_err)?;
            let counterparty = match self.role {
                SwapRole::Maker => board
                    .taker
                    .as_ref()
                    .map(|s| s.adaptor_secp_hex.clone())
                    .ok_or_else(|| SwapError::Journal("taker setup missing".into()))?,
                SwapRole::Taker => board
                    .maker
                    .as_ref()
                    .map(|s| s.adaptor_secp_hex.clone())
                    .ok_or_else(|| SwapError::Journal("maker setup missing".into()))?,
            };
            let refund = board
                .refund_adaptor
                .as_ref()
                .map(|a| a.to_hex_blob())
                .transpose()?;
            (counterparty, refund)
        };
        let journal = RecoveryJournal {
            schema_version: JOURNAL_SCHEMA_VERSION,
            swap_id: session.swap_id.clone(),
            network: session.offer.network,
            role: self.role,
            state: SwapState::JournalPersisted,
            t_kas_refund_secs: session.offer.t_kas_refund_secs,
            t_zkas_refund_secs: session.offer.t_zkas_refund_secs,
            offer: session.offer.clone(),
            kas_lock_id: None,
            zkas_lock_id: None,
            local_share_hex: self.adaptor_share.to_le_hex(),
            counterparty_adaptor_hex,
            refund_adaptor_hex,
        };
        journal.save_atomic(&self.journal_path)?;
        session.transition("persist_journal", SwapState::JournalPersisted)?;
        Ok(())
    }

    pub fn reload_journal(&self) -> Result<RecoveryJournal> {
        RecoveryJournal::load(&self.journal_path)
    }

    fn observe_zkas_lock(&self, session: &mut SwapSession) -> Result<()> {
        let lock_id = zkas_lock_id(&session.offer);
        let lock = self.ledger.zkas_lock(&lock_id)?;
        if lock.claimed || lock.refunded {
            return Err(SwapError::Ledger("ZKAS escrow is not active".into()));
        }
        session.zkas_lock_id = Some(lock_id);
        if session.state == SwapState::JournalPersisted {
            session.transition("observe_zkas", SwapState::ZkasLocked)?;
        }
        Ok(())
    }

    fn observe_kas_lock(&self, session: &mut SwapSession) -> Result<()> {
        let lock_id = kas_lock_id(&session.offer);
        let lock = self.ledger.kas_lock(&lock_id)?;
        if lock.claimed || lock.refunded {
            return Err(SwapError::Ledger("KAS lock is not active".into()));
        }
        session.kas_lock_id = Some(lock_id);
        if session.state == SwapState::ZkasLocked {
            session.transition("observe_kas", SwapState::KasLocked)?;
        }
        Ok(())
    }
}

impl SwapEngine for KasZkasEngine {
    type Offer = SwapOffer;
    type Session = SwapSession;

    fn prepare(&self, offer: &Self::Offer) -> Result<Self::Session> {
        offer.validate()?;
        let swap_id = format!("{}-{}", offer.offer_id, role_label(self.role));
        let mut session = SwapSession::new(swap_id, self.role, offer.clone());
        session.transition("prepare", SwapState::Prepared)?;
        self.publish_setup()?;
        Ok(session)
    }

    fn lock(&self, session: &mut Self::Session) -> Result<LockReceipt> {
        RecoveryJournal::load(&self.journal_path)?;
        match self.role {
            SwapRole::Maker => {
                if session.state != SwapState::JournalPersisted {
                    return Err(SwapError::IllegalTransition {
                        from: session.state.to_string(),
                        action: "lock_zkas".into(),
                    });
                }
                let (maker, taker) = setups(&self.board)?;
                let note = lock_from_points(
                    &parse_point(&maker.adaptor_pallas_hex)?,
                    &parse_point(&taker.adaptor_pallas_hex)?,
                )?;
                let lock_id = zkas_lock_id(&session.offer);
                self.ledger.lock_zkas(
                    &lock_id,
                    &self.zkas_address,
                    session.offer.zkas_amount_zats,
                    note,
                )?;
                session.zkas_lock_id = Some(lock_id.clone());
                session.transition("lock_zkas", SwapState::ZkasLocked)?;
                let mut board = self.board.lock().map_err(mutex_err)?;
                board.escrow_confirmed = true;
                Ok(LockReceipt {
                    swap_id: session.swap_id.clone(),
                    kas_lock_id: None,
                    zkas_lock_id: Some(lock_id),
                })
            }
            SwapRole::Taker => {
                self.observe_zkas_lock(session)?;
                let lock_id = kas_lock_id(&session.offer);
                self.ledger.lock_kas(
                    &lock_id,
                    &self.kas_address,
                    session.offer.kas_amount_sompi,
                )?;
                session.kas_lock_id = Some(lock_id.clone());
                session.transition("lock_kas", SwapState::KasLocked)?;

                let maker = {
                    let board = self.board.lock().map_err(mutex_err)?;
                    if !board.escrow_confirmed {
                        return Err(SwapError::CounterpartyVerification(
                            "refusing to release tx_buy adaptor before the ZKAS escrow is confirmed"
                                .into(),
                        ));
                    }
                    board.maker.clone().ok_or_else(|| {
                        SwapError::CounterpartyVerification("maker setup missing".into())
                    })?
                };
                let buy_sighash = sighash(
                    b"TX_BUY",
                    &session.offer.offer_id,
                    session.offer.kas_amount_sompi,
                );
                let maker_adaptor = parse_secp_pubkey(&maker.adaptor_secp_hex)?;
                let adaptor = encrypt_adaptor(&self.kas_spend, &maker_adaptor, &buy_sighash)?;
                verify_adaptor(
                    &adaptor,
                    &xonly_from_secret(&self.kas_spend),
                    &maker_adaptor,
                    &buy_sighash,
                )?;
                let mut board = self.board.lock().map_err(mutex_err)?;
                board.buy_adaptor = Some(adaptor);

                Ok(LockReceipt {
                    swap_id: session.swap_id.clone(),
                    kas_lock_id: Some(lock_id),
                    zkas_lock_id: session.zkas_lock_id.clone(),
                })
            }
        }
    }

    fn verify_counterparty(&self, session: &Self::Session) -> Result<()> {
        let (maker, taker) = setups(&self.board)?;
        verify_setup_points(&maker)?;
        verify_setup_points(&taker)?;
        match self.role {
            SwapRole::Maker => {
                let lock = self.ledger.kas_lock(&kas_lock_id(&session.offer))?;
                if lock.claimed || lock.refunded {
                    return Err(SwapError::CounterpartyVerification(
                        "KAS lock is not active".into(),
                    ));
                }
                let board = self.board.lock().map_err(mutex_err)?;
                if !board.escrow_confirmed {
                    return Err(SwapError::CounterpartyVerification(
                        "ZKAS escrow is not confirmed".into(),
                    ));
                }
                let adaptor = board.buy_adaptor.as_ref().ok_or_else(|| {
                    SwapError::CounterpartyVerification("buy adaptor missing".into())
                })?;
                let buy_sighash = sighash(
                    b"TX_BUY",
                    &session.offer.offer_id,
                    session.offer.kas_amount_sompi,
                );
                verify_adaptor(
                    adaptor,
                    &parse_xonly(&taker.kas_xonly_hex)?,
                    &parse_secp_pubkey(&maker.adaptor_secp_hex)?,
                    &buy_sighash,
                )?;
            }
            SwapRole::Taker => {
                let lock = self.ledger.zkas_lock(&zkas_lock_id(&session.offer))?;
                if lock.claimed || lock.refunded {
                    return Err(SwapError::CounterpartyVerification(
                        "ZKAS escrow is not active".into(),
                    ));
                }
            }
        }
        Ok(())
    }

    fn claim(&self, session: &mut Self::Session) -> Result<ClaimReceipt> {
        match self.role {
            SwapRole::Maker => {
                self.observe_kas_lock(session)?;
                self.verify_counterparty(session)?;
                if session.state == SwapState::KasLocked {
                    session.transition("verify", SwapState::CounterpartyVerified)?;
                }
                if session.state != SwapState::CounterpartyVerified {
                    return Err(SwapError::IllegalTransition {
                        from: session.state.to_string(),
                        action: "claim".into(),
                    });
                }
                let adaptor = {
                    let board = self.board.lock().map_err(mutex_err)?;
                    board.buy_adaptor.clone().ok_or_else(|| {
                        SwapError::CounterpartyVerification("buy adaptor missing".into())
                    })?
                };
                let published = complete_adaptor(&adaptor, &self.adaptor_share.to_secp_secret()?)?;
                let buy_sighash = sighash(
                    b"TX_BUY",
                    &session.offer.offer_id,
                    session.offer.kas_amount_sompi,
                );
                let taker = setups(&self.board)?.1;
                verify_bip340(
                    &published,
                    &buy_sighash,
                    &parse_xonly(&taker.kas_xonly_hex)?,
                )?;
                self.ledger
                    .claim_kas(&kas_lock_id(&session.offer), &self.kas_address)?;
                self.board.lock().map_err(mutex_err)?.kas_claim_sig = Some(published);
                session.transition("claim_kas", SwapState::KasClaimed)?;
                session.transition("settle_maker", SwapState::Settled)?;
                Ok(ClaimReceipt {
                    swap_id: session.swap_id.clone(),
                    claimed_asset: "KAS".into(),
                    destination: self.kas_address.clone(),
                })
            }
            SwapRole::Taker => {
                self.verify_counterparty_claim_ready(session)?;
                let (published, adaptor) = {
                    let board = self.board.lock().map_err(mutex_err)?;
                    let published = board.kas_claim_sig.ok_or_else(|| {
                        SwapError::CounterpartyVerification(
                            "KAS claim signature has not been published".into(),
                        )
                    })?;
                    let adaptor = board.buy_adaptor.clone().ok_or_else(|| {
                        SwapError::CounterpartyVerification("buy adaptor missing".into())
                    })?;
                    (published, adaptor)
                };
                let recovered = recover_adaptor_secret(&adaptor, &published)?;
                let maker_share = secp_secret_to_scalar(&recovered)?;
                let maker = setups(&self.board)?.0;
                if maker_share.to_secp_pubkey()? != parse_secp_pubkey(&maker.adaptor_secp_hex)? {
                    return Err(SwapError::Crypto(
                        "extracted maker adaptor share does not match setup".into(),
                    ));
                }
                let lock = self.ledger.zkas_lock(&zkas_lock_id(&session.offer))?;
                spend_with_shares(&lock.note, &maker_share, &self.adaptor_share)?;
                self.ledger
                    .claim_zkas(&zkas_lock_id(&session.offer), &self.zkas_address)?;
                if session.state == SwapState::KasLocked {
                    session.transition("verify", SwapState::CounterpartyVerified)?;
                }
                if session.state == SwapState::CounterpartyVerified {
                    session.transition("observe_kas_claim", SwapState::KasClaimed)?;
                }
                session.revealed_secret_hex = Some(maker_share.to_le_hex());
                session.transition("claim_zkas", SwapState::Settled)?;
                Ok(ClaimReceipt {
                    swap_id: session.swap_id.clone(),
                    claimed_asset: "ZKAS".into(),
                    destination: self.zkas_address.clone(),
                })
            }
        }
    }

    fn refund(&self, session: &mut Self::Session) -> Result<RefundReceipt> {
        match self.role {
            SwapRole::Maker => self.refund_maker(session),
            SwapRole::Taker => self.refund_taker(session),
        }
    }
}

impl KasZkasEngine {
    fn verify_counterparty_claim_ready(&self, session: &SwapSession) -> Result<()> {
        if session.kas_lock_id.is_none() && session.state != SwapState::KasLocked {
            return Err(SwapError::IllegalTransition {
                from: session.state.to_string(),
                action: "claim".into(),
            });
        }
        Ok(())
    }

    fn refund_maker(&self, session: &mut SwapSession) -> Result<RefundReceipt> {
        let kas_id = kas_lock_id(&session.offer);
        let zkas_id = zkas_lock_id(&session.offer);
        if let Ok(kas_lock) = self.ledger.kas_lock(&kas_id) {
            if kas_lock.refunded {
                let refund_sig = self
                    .board
                    .lock()
                    .map_err(mutex_err)?
                    .kas_refund_sig
                    .ok_or_else(|| SwapError::Crypto("KAS refund signature missing".into()))?;
                let adaptor = self
                    .board
                    .lock()
                    .map_err(mutex_err)?
                    .refund_adaptor
                    .clone()
                    .ok_or_else(|| SwapError::Crypto("refund adaptor missing".into()))?;
                let recovered = recover_adaptor_secret(&adaptor, &refund_sig)?;
                let taker_share = secp_secret_to_scalar(&recovered)?;
                let lock = self.ledger.zkas_lock(&zkas_id)?;
                spend_with_shares(&lock.note, &self.adaptor_share, &taker_share)?;
                self.ledger.claim_zkas(&zkas_id, &self.zkas_address)?;
                if session.state == SwapState::ZkasLocked {
                    session.transition("refund_zkas_after_kas", SwapState::Refunded)?;
                }
                return Ok(RefundReceipt {
                    swap_id: session.swap_id.clone(),
                    refunded_asset: "ZKAS".into(),
                    destination: self.zkas_address.clone(),
                });
            }
            if !kas_lock.claimed {
                return Err(SwapError::Other(
                    "KAS is locked; maker refund waits for the taker timeout path".into(),
                ));
            }
        }

        let ready = self.board.lock().map_err(mutex_err)?.zkas_refund_ready;
        if !ready {
            return Err(SwapError::Crypto(
                "ZKAS refund was not pre-signed during handshake".into(),
            ));
        }
        self.ledger
            .refund_zkas(&zkas_id, session.offer.t_zkas_refund_secs)?;
        session.transition("refund_zkas_timeout", SwapState::Refunded)?;
        Ok(RefundReceipt {
            swap_id: session.swap_id.clone(),
            refunded_asset: "ZKAS".into(),
            destination: self.zkas_address.clone(),
        })
    }

    fn refund_taker(&self, session: &mut SwapSession) -> Result<RefundReceipt> {
        let adaptor = self
            .board
            .lock()
            .map_err(mutex_err)?
            .refund_adaptor
            .clone()
            .ok_or_else(|| SwapError::Crypto("refund adaptor missing".into()))?;
        let published = complete_adaptor(&adaptor, &self.adaptor_share.to_secp_secret()?)?;
        let refund_sighash = sighash(
            b"TX_REFUND",
            &session.offer.offer_id,
            session.offer.kas_amount_sompi,
        );
        let maker = setups(&self.board)?.0;
        verify_bip340(
            &published,
            &refund_sighash,
            &parse_xonly(&maker.kas_xonly_hex)?,
        )?;
        self.ledger.refund_kas(
            &kas_lock_id(&session.offer),
            session.offer.t_kas_refund_secs,
        )?;
        self.board.lock().map_err(mutex_err)?.kas_refund_sig = Some(published);
        if session.state == SwapState::KasLocked {
            session.transition("refund_kas", SwapState::Refunded)?;
        }
        Ok(RefundReceipt {
            swap_id: session.swap_id.clone(),
            refunded_asset: "KAS".into(),
            destination: self.kas_address.clone(),
        })
    }
}

fn role_label(role: SwapRole) -> &'static str {
    match role {
        SwapRole::Maker => "maker",
        SwapRole::Taker => "taker",
    }
}

fn zkas_lock_id(offer: &SwapOffer) -> String {
    format!("{}-zkas", offer.offer_id)
}

fn kas_lock_id(offer: &SwapOffer) -> String {
    format!("{}-kas", offer.offer_id)
}

fn scalar_from_keystore(bytes: &[u8; 32]) -> Result<SwapScalar> {
    let mut le = *bytes;
    le[31] &= 0x0F;
    if le.iter().all(|b| *b == 0) {
        le[0] = 1;
    }
    SwapScalar::from_le_bytes(le)
}

fn secp_secret_to_scalar(sk: &SecretKey) -> Result<SwapScalar> {
    let mut le = sk.secret_bytes();
    le.reverse();
    SwapScalar::from_le_bytes(le)
}

fn sighash(domain: &[u8], swap_id: &str, amount: u64) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"ZOV_SIGHASH_V1");
    hasher.update(domain);
    hasher.update(swap_id.as_bytes());
    hasher.update(amount.to_le_bytes());
    hasher.finalize().into()
}

fn parse_secp_pubkey(hex_str: &str) -> Result<PublicKey> {
    let raw = hex::decode(hex_str).map_err(|e| SwapError::Crypto(e.to_string()))?;
    PublicKey::from_slice(&raw).map_err(|e| SwapError::Crypto(e.to_string()))
}

fn parse_xonly(hex_str: &str) -> Result<secp256k1::XOnlyPublicKey> {
    let raw = hex::decode(hex_str).map_err(|e| SwapError::Crypto(e.to_string()))?;
    secp256k1::XOnlyPublicKey::from_slice(&raw).map_err(|e| SwapError::Crypto(e.to_string()))
}

fn verify_setup_points(setup: &PublicSetup) -> Result<()> {
    parse_secp_pubkey(&setup.adaptor_secp_hex)?;
    parse_point(&setup.adaptor_pallas_hex)?;
    parse_xonly(&setup.kas_xonly_hex)?;
    Ok(())
}

fn setups(board: &Arc<Mutex<SwapBoard>>) -> Result<(PublicSetup, PublicSetup)> {
    let board = board.lock().map_err(mutex_err)?;
    let maker = board
        .maker
        .clone()
        .ok_or_else(|| SwapError::CounterpartyVerification("maker setup missing".into()))?;
    let taker = board
        .taker
        .clone()
        .ok_or_else(|| SwapError::CounterpartyVerification("taker setup missing".into()))?;
    Ok((maker, taker))
}

fn mutex_err<T>(_: T) -> SwapError {
    SwapError::Other("swap board mutex poisoned".into())
}
