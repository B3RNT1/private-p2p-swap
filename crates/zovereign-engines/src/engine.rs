//! Generic local/simnet [`SwapEngine`] for BTC, XMR, ZEC, ZMR, and USDT versus ZKAS.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use curve25519_dalek::scalar::Scalar as EdScalar;
use secp256k1::{PublicKey, Secp256k1, SecretKey};
use sha2::{Digest, Sha256};
use zovereign_core::{
    demo_address, validate_pair_address, AddressSide, ClaimReceipt, LockReceipt, Network,
    RecoveryJournal, RefundReceipt, Result, SwapEngine, SwapError, SwapOffer, SwapPair, SwapRole,
    SwapSession, SwapState, JOURNAL_SCHEMA_VERSION,
};
use zovereign_engine_kas_zkas::adaptor::{
    complete_adaptor, encrypt_adaptor, recover_adaptor_secret, verify_adaptor, verify_bip340,
    xonly_from_secret, AdaptorSignature,
};
use zovereign_engine_kas_zkas::pallas_lock::{
    lock_from_points, parse_point, point_hex, share_point, spend_with_shares,
};
use zovereign_engine_kas_zkas::scalar::SwapScalar;
use zovereign_keystore::PartySecrets;

use crate::adaptor_ed25519::{
    complete_adaptor as ed_complete, encrypt_adaptor as ed_encrypt, parse_point as ed_parse_point,
    point_hex as ed_point_hex, pubkey_from_secret, recover_adaptor_secret as ed_recover,
    scalar_from_bytes, verify_adaptor as ed_verify, verify_completed, EdAdaptorSignature,
};
use crate::ledger::PairLedger;

#[derive(Clone, Debug)]
pub struct PairPublicSetup {
    pub role: SwapRole,
    pub base_address: String,
    pub quote_address: String,
    pub spend_pub_hex: String,
    pub adaptor_curve_hex: String,
    pub adaptor_pallas_hex: String,
}

#[derive(Clone, Debug)]
pub enum PairAdaptor {
    Schnorr(AdaptorSignature),
    Ed25519(EdAdaptorSignature),
}

#[derive(Debug, Default)]
pub struct PairBoard {
    pub maker: Option<PairPublicSetup>,
    pub taker: Option<PairPublicSetup>,
    pub buy_adaptor: Option<PairAdaptor>,
    pub refund_adaptor: Option<PairAdaptor>,
    pub base_claim_sig: Option<Vec<u8>>,
    pub base_refund_sig: Option<Vec<u8>>,
    pub quote_refund_ready: bool,
    pub escrow_confirmed: bool,
}

impl PairBoard {
    pub fn new() -> Self {
        Self::default()
    }
}

enum SpendKey {
    Schnorr(SecretKey),
    Ed25519(EdScalar),
}

/// Local/simnet engine for one peer of a non-KAS pair.
pub struct PairEngine {
    pair: SwapPair,
    role: SwapRole,
    network: Network,
    ledger: PairLedger,
    board: Arc<Mutex<PairBoard>>,
    journal_path: PathBuf,
    spend: SpendKey,
    adaptor_share: SwapScalar,
    base_address: String,
    quote_address: String,
}

impl PairEngine {
    pub fn new(
        pair: SwapPair,
        role: SwapRole,
        secrets: &PartySecrets,
        ledger: PairLedger,
        board: Arc<Mutex<PairBoard>>,
        journal_path: PathBuf,
        network: Network,
    ) -> Result<Self> {
        let adaptor_share = scalar_from_keystore(secrets.adaptor_share())?;
        let spend = match pair {
            SwapPair::XmrZkas => SpendKey::Ed25519(scalar_from_bytes(*secrets.kas_spend_key())),
            _ => {
                SpendKey::Schnorr(scalar_from_keystore(secrets.kas_spend_key())?.to_secp_secret()?)
            }
        };
        let payload = match &spend {
            SpendKey::Schnorr(sk) => {
                let secp = Secp256k1::new();
                hex::encode(&sk.x_only_public_key(&secp).0.serialize()[..16])
            }
            SpendKey::Ed25519(sk) => {
                hex::encode(&pubkey_from_secret(sk).compress().to_bytes()[..16])
            }
        };
        let pallas = share_point(&adaptor_share)?;
        let base_address = demo_address(pair, network, AddressSide::Base, &payload);
        let quote_address =
            demo_address(pair, network, AddressSide::Quote, &point_hex(&pallas)[..32]);
        validate_pair_address(pair, network, &base_address, AddressSide::Base)?;
        validate_pair_address(pair, network, &quote_address, AddressSide::Quote)?;
        Ok(Self {
            pair,
            role,
            network,
            ledger,
            board,
            journal_path,
            spend,
            adaptor_share,
            base_address,
            quote_address,
        })
    }

    pub fn pair(&self) -> SwapPair {
        self.pair
    }

    pub fn role(&self) -> SwapRole {
        self.role
    }

    pub fn base_address(&self) -> &str {
        &self.base_address
    }

    pub fn quote_address(&self) -> &str {
        &self.quote_address
    }

    pub fn journal_path(&self) -> &Path {
        &self.journal_path
    }

    pub fn public_setup(&self) -> Result<PairPublicSetup> {
        let spend_pub_hex = match &self.spend {
            SpendKey::Schnorr(sk) => hex::encode(xonly_from_secret(sk).serialize()),
            SpendKey::Ed25519(sk) => ed_point_hex(&pubkey_from_secret(sk)),
        };
        let adaptor_curve_hex = match self.pair {
            SwapPair::XmrZkas => {
                let scalar = self.adaptor_share.to_le_bytes();
                ed_point_hex(&pubkey_from_secret(&scalar_from_bytes(scalar)))
            }
            _ => hex::encode(self.adaptor_share.to_secp_pubkey()?.serialize()),
        };
        let pallas_pk = share_point(&self.adaptor_share)?;
        Ok(PairPublicSetup {
            role: self.role,
            base_address: self.base_address.clone(),
            quote_address: self.quote_address.clone(),
            spend_pub_hex,
            adaptor_curve_hex,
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

    pub fn set_refund_adaptor_json(&self, blob: &str) -> Result<()> {
        let adaptor = if self.pair == SwapPair::XmrZkas {
            PairAdaptor::Ed25519(
                serde_json::from_str(blob).map_err(|e| SwapError::Crypto(e.to_string()))?,
            )
        } else {
            PairAdaptor::Schnorr(AdaptorSignature::from_hex_blob(blob)?)
        };
        let mut board = self.board.lock().map_err(mutex_err)?;
        board.refund_adaptor = Some(adaptor);
        board.quote_refund_ready = true;
        Ok(())
    }

    pub fn refund_adaptor_json(&self) -> Result<Option<String>> {
        let board = self.board.lock().map_err(mutex_err)?;
        board.refund_adaptor.as_ref().map(adaptor_blob).transpose()
    }

    pub fn set_buy_adaptor_json(&self, blob: &str) -> Result<()> {
        let adaptor = if self.pair == SwapPair::XmrZkas {
            PairAdaptor::Ed25519(
                serde_json::from_str(blob).map_err(|e| SwapError::Crypto(e.to_string()))?,
            )
        } else {
            PairAdaptor::Schnorr(AdaptorSignature::from_hex_blob(blob)?)
        };
        self.board.lock().map_err(mutex_err)?.buy_adaptor = Some(adaptor);
        Ok(())
    }

    pub fn buy_adaptor_json(&self) -> Result<String> {
        let board = self.board.lock().map_err(mutex_err)?;
        let adaptor = board
            .buy_adaptor
            .as_ref()
            .ok_or_else(|| SwapError::Crypto("buy adaptor missing".into()))?;
        adaptor_blob(adaptor)
    }

    pub fn set_claim_sig_hex(&self, hex_sig: &str) -> Result<()> {
        let raw = hex::decode(hex_sig).map_err(|e| SwapError::Crypto(e.to_string()))?;
        self.board.lock().map_err(mutex_err)?.base_claim_sig = Some(raw);
        Ok(())
    }

    pub fn claim_sig_hex(&self) -> Result<String> {
        let board = self.board.lock().map_err(mutex_err)?;
        let sig = board
            .base_claim_sig
            .as_ref()
            .ok_or_else(|| SwapError::Crypto("claim signature missing".into()))?;
        Ok(hex::encode(sig))
    }

    pub fn mark_escrow_confirmed(&self) -> Result<()> {
        self.board.lock().map_err(mutex_err)?.escrow_confirmed = true;
        Ok(())
    }

    pub fn observe_remote_quote(
        &self,
        session: &mut SwapSession,
        owner: &str,
        amount: u64,
        note_hex: &str,
    ) -> Result<()> {
        let lock_id = quote_lock_id(&session.offer);
        let note = zovereign_engine_kas_zkas::pallas_lock::SharedNoteLock {
            ak_shared_hex: note_hex.to_string(),
            address_payload_hex: note_hex.to_string(),
        };
        self.ledger
            .observe_remote_quote(&lock_id, owner, amount, note);
        session.zkas_lock_id = Some(lock_id);
        if session.state == SwapState::JournalPersisted {
            session.transition("observe_remote_zkas", SwapState::ZkasLocked)?;
        }
        self.mark_escrow_confirmed()?;
        Ok(())
    }

    pub fn observe_remote_base(
        &self,
        session: &mut SwapSession,
        owner: &str,
        amount: u64,
    ) -> Result<()> {
        let lock_id = base_lock_id(&session.offer);
        self.ledger.observe_remote_base(&lock_id, owner, amount);
        session.kas_lock_id = Some(lock_id);
        if session.state == SwapState::ZkasLocked {
            session.transition("observe_remote_base", SwapState::KasLocked)?;
        }
        Ok(())
    }

    pub fn quote_note_hex(&self, session: &SwapSession) -> Result<String> {
        Ok(self
            .ledger
            .quote_lock(&quote_lock_id(&session.offer))?
            .note
            .ak_shared_hex)
    }

    pub fn ingest_setup(&self, setup: PairPublicSetup) -> Result<()> {
        validate_pair_address(
            self.pair,
            self.network,
            &setup.base_address,
            AddressSide::Base,
        )?;
        validate_pair_address(
            self.pair,
            self.network,
            &setup.quote_address,
            AddressSide::Quote,
        )?;
        parse_point(&setup.adaptor_pallas_hex)?;
        let mut board = self.board.lock().map_err(mutex_err)?;
        match setup.role {
            SwapRole::Maker => board.maker = Some(setup),
            SwapRole::Taker => board.taker = Some(setup),
        }
        Ok(())
    }

    pub fn finish_handshake(&self, session: &SwapSession) -> Result<()> {
        if session.state != SwapState::Prepared {
            return Err(SwapError::IllegalTransition {
                from: session.state.to_string(),
                action: "handshake".into(),
            });
        }
        let (maker, taker) = setups(&self.board)?;
        parse_point(&maker.adaptor_pallas_hex)?;
        parse_point(&taker.adaptor_pallas_hex)?;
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
            let adaptor =
                self.encrypt_for_counterparty(&taker.adaptor_curve_hex, &refund_sighash)?;
            let mut board = self.board.lock().map_err(mutex_err)?;
            board.refund_adaptor = Some(adaptor);
            board.quote_refund_ready = true;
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
                    .map(|s| s.adaptor_curve_hex.clone())
                    .ok_or_else(|| SwapError::Journal("taker setup missing".into()))?,
                SwapRole::Taker => board
                    .maker
                    .as_ref()
                    .map(|s| s.adaptor_curve_hex.clone())
                    .ok_or_else(|| SwapError::Journal("maker setup missing".into()))?,
            };
            let refund = board
                .refund_adaptor
                .as_ref()
                .map(adaptor_blob)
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

    pub fn board(&self) -> Arc<Mutex<PairBoard>> {
        self.board.clone()
    }

    pub fn ledger(&self) -> PairLedger {
        self.ledger.clone()
    }

    fn observe_quote_lock(&self, session: &mut SwapSession) -> Result<()> {
        let lock_id = quote_lock_id(&session.offer);
        let lock = self.ledger.quote_lock(&lock_id)?;
        if lock.claimed || lock.refunded {
            return Err(SwapError::Ledger("ZKAS escrow is not active".into()));
        }
        session.zkas_lock_id = Some(lock_id);
        if session.state == SwapState::JournalPersisted {
            session.transition("observe_zkas", SwapState::ZkasLocked)?;
        }
        Ok(())
    }

    fn observe_base_lock(&self, session: &mut SwapSession) -> Result<()> {
        let lock_id = base_lock_id(&session.offer);
        let lock = self.ledger.base_lock(&lock_id)?;
        if lock.claimed || lock.refunded {
            return Err(SwapError::Ledger("base lock is not active".into()));
        }
        session.kas_lock_id = Some(lock_id);
        if session.state == SwapState::ZkasLocked {
            session.transition("observe_base", SwapState::KasLocked)?;
        }
        Ok(())
    }

    fn encrypt_for_counterparty(&self, adaptor_hex: &str, msg: &[u8; 32]) -> Result<PairAdaptor> {
        match &self.spend {
            SpendKey::Schnorr(sk) => {
                let adaptor_pub = parse_secp_pubkey(adaptor_hex)?;
                let adaptor = encrypt_adaptor(sk, &adaptor_pub, msg)?;
                verify_adaptor(&adaptor, &xonly_from_secret(sk), &adaptor_pub, msg)?;
                Ok(PairAdaptor::Schnorr(adaptor))
            }
            SpendKey::Ed25519(sk) => {
                let adaptor_pub = ed_parse_point(adaptor_hex)?;
                let adaptor = ed_encrypt(sk, &adaptor_pub, msg)?;
                ed_verify(&adaptor, &pubkey_from_secret(sk), &adaptor_pub, msg)?;
                Ok(PairAdaptor::Ed25519(adaptor))
            }
        }
    }

    fn complete_local(&self, adaptor: &PairAdaptor) -> Result<Vec<u8>> {
        match (adaptor, &self.spend) {
            (PairAdaptor::Schnorr(sig), SpendKey::Schnorr(_)) => {
                Ok(complete_adaptor(sig, &self.adaptor_share.to_secp_secret()?)?.to_vec())
            }
            (PairAdaptor::Ed25519(sig), SpendKey::Ed25519(_)) => {
                let secret = scalar_from_bytes(self.adaptor_share.to_le_bytes());
                Ok(ed_complete(sig, &secret)?.to_vec())
            }
            _ => Err(SwapError::Crypto("adaptor curve mismatch".into())),
        }
    }
}

impl SwapEngine for PairEngine {
    type Offer = SwapOffer;
    type Session = SwapSession;

    fn prepare(&self, offer: &Self::Offer) -> Result<Self::Session> {
        offer.validate()?;
        if offer.pair != self.pair {
            return Err(SwapError::InvalidOffer(format!(
                "engine pair {} cannot prepare offer pair {}",
                self.pair, offer.pair
            )));
        }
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
                let lock_id = quote_lock_id(&session.offer);
                self.ledger.lock_quote(
                    &lock_id,
                    &self.quote_address,
                    session.offer.zkas_amount_zats,
                    note,
                )?;
                session.zkas_lock_id = Some(lock_id.clone());
                session.transition("lock_zkas", SwapState::ZkasLocked)?;
                self.board.lock().map_err(mutex_err)?.escrow_confirmed = true;
                Ok(LockReceipt {
                    swap_id: session.swap_id.clone(),
                    kas_lock_id: None,
                    zkas_lock_id: Some(lock_id),
                })
            }
            SwapRole::Taker => {
                self.observe_quote_lock(session)?;
                let lock_id = base_lock_id(&session.offer);
                self.ledger.lock_base(
                    &lock_id,
                    &self.base_address,
                    session.offer.kas_amount_sompi,
                )?;
                session.kas_lock_id = Some(lock_id.clone());
                session.transition("lock_base", SwapState::KasLocked)?;
                let maker = {
                    let board = self.board.lock().map_err(mutex_err)?;
                    if !board.escrow_confirmed {
                        return Err(SwapError::CounterpartyVerification(
                            "refusing to release buy adaptor before the ZKAS escrow is confirmed"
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
                let adaptor =
                    self.encrypt_for_counterparty(&maker.adaptor_curve_hex, &buy_sighash)?;
                self.board.lock().map_err(mutex_err)?.buy_adaptor = Some(adaptor);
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
        parse_point(&maker.adaptor_pallas_hex)?;
        parse_point(&taker.adaptor_pallas_hex)?;
        match self.role {
            SwapRole::Maker => {
                let lock = self.ledger.base_lock(&base_lock_id(&session.offer))?;
                if lock.claimed || lock.refunded {
                    return Err(SwapError::CounterpartyVerification(
                        "base lock is not active".into(),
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
                verify_pair_adaptor(
                    self.pair,
                    adaptor,
                    &taker.spend_pub_hex,
                    &maker.adaptor_curve_hex,
                    &buy_sighash,
                )?;
            }
            SwapRole::Taker => {
                let lock = self.ledger.quote_lock(&quote_lock_id(&session.offer))?;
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
                self.observe_base_lock(session)?;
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
                let adaptor = self
                    .board
                    .lock()
                    .map_err(mutex_err)?
                    .buy_adaptor
                    .clone()
                    .ok_or_else(|| {
                        SwapError::CounterpartyVerification("buy adaptor missing".into())
                    })?;
                let published = self.complete_local(&adaptor)?;
                let buy_sighash = sighash(
                    b"TX_BUY",
                    &session.offer.offer_id,
                    session.offer.kas_amount_sompi,
                );
                let taker = setups(&self.board)?.1;
                verify_published(self.pair, &published, &buy_sighash, &taker.spend_pub_hex)?;
                self.ledger
                    .claim_base(&base_lock_id(&session.offer), &self.base_address)?;
                self.board.lock().map_err(mutex_err)?.base_claim_sig = Some(published);
                session.transition("claim_base", SwapState::KasClaimed)?;
                session.transition("settle_maker", SwapState::Settled)?;
                Ok(ClaimReceipt {
                    swap_id: session.swap_id.clone(),
                    claimed_asset: self.pair.base_asset().into(),
                    destination: self.base_address.clone(),
                })
            }
            SwapRole::Taker => {
                if session.kas_lock_id.is_none() && session.state != SwapState::KasLocked {
                    return Err(SwapError::IllegalTransition {
                        from: session.state.to_string(),
                        action: "claim".into(),
                    });
                }
                let (published, adaptor) = {
                    let board = self.board.lock().map_err(mutex_err)?;
                    let published = board.base_claim_sig.clone().ok_or_else(|| {
                        SwapError::CounterpartyVerification(
                            "base claim signature has not been published".into(),
                        )
                    })?;
                    let adaptor = board.buy_adaptor.clone().ok_or_else(|| {
                        SwapError::CounterpartyVerification("buy adaptor missing".into())
                    })?;
                    (published, adaptor)
                };
                let maker_share = recover_share(self.pair, &adaptor, &published)?;
                let maker = setups(&self.board)?.0;
                verify_recovered_share(self.pair, &maker_share, &maker.adaptor_curve_hex)?;
                let lock = self.ledger.quote_lock(&quote_lock_id(&session.offer))?;
                spend_with_shares(&lock.note, &maker_share, &self.adaptor_share)?;
                self.ledger
                    .claim_quote(&quote_lock_id(&session.offer), &self.quote_address)?;
                if session.state == SwapState::KasLocked {
                    session.transition("verify", SwapState::CounterpartyVerified)?;
                }
                if session.state == SwapState::CounterpartyVerified {
                    session.transition("observe_base_claim", SwapState::KasClaimed)?;
                }
                session.revealed_secret_hex = Some(maker_share.to_le_hex());
                session.transition("claim_zkas", SwapState::Settled)?;
                Ok(ClaimReceipt {
                    swap_id: session.swap_id.clone(),
                    claimed_asset: "ZKAS".into(),
                    destination: self.quote_address.clone(),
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

impl PairEngine {
    fn refund_maker(&self, session: &mut SwapSession) -> Result<RefundReceipt> {
        let base_id = base_lock_id(&session.offer);
        let quote_id = quote_lock_id(&session.offer);
        if let Ok(base_lock) = self.ledger.base_lock(&base_id) {
            if base_lock.refunded {
                let refund_sig = self
                    .board
                    .lock()
                    .map_err(mutex_err)?
                    .base_refund_sig
                    .clone()
                    .ok_or_else(|| SwapError::Crypto("base refund signature missing".into()))?;
                let adaptor = self
                    .board
                    .lock()
                    .map_err(mutex_err)?
                    .refund_adaptor
                    .clone()
                    .ok_or_else(|| SwapError::Crypto("refund adaptor missing".into()))?;
                let taker_share = recover_share(self.pair, &adaptor, &refund_sig)?;
                let lock = self.ledger.quote_lock(&quote_id)?;
                spend_with_shares(&lock.note, &self.adaptor_share, &taker_share)?;
                self.ledger.claim_quote(&quote_id, &self.quote_address)?;
                if session.state == SwapState::ZkasLocked {
                    session.transition("refund_zkas_after_base", SwapState::Refunded)?;
                }
                return Ok(RefundReceipt {
                    swap_id: session.swap_id.clone(),
                    refunded_asset: "ZKAS".into(),
                    destination: self.quote_address.clone(),
                });
            }
            if !base_lock.claimed {
                return Err(SwapError::Other(
                    "base asset is locked; maker refund waits for the taker timeout path".into(),
                ));
            }
        }

        let ready = self.board.lock().map_err(mutex_err)?.quote_refund_ready;
        if !ready {
            return Err(SwapError::Crypto(
                "ZKAS refund was not pre-signed during handshake".into(),
            ));
        }
        self.ledger
            .refund_quote(&quote_id, session.offer.t_zkas_refund_secs)?;
        session.transition("refund_zkas_timeout", SwapState::Refunded)?;
        Ok(RefundReceipt {
            swap_id: session.swap_id.clone(),
            refunded_asset: "ZKAS".into(),
            destination: self.quote_address.clone(),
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
        let published = self.complete_local(&adaptor)?;
        let refund_sighash = sighash(
            b"TX_REFUND",
            &session.offer.offer_id,
            session.offer.kas_amount_sompi,
        );
        let maker = setups(&self.board)?.0;
        verify_published(self.pair, &published, &refund_sighash, &maker.spend_pub_hex)?;
        self.ledger.refund_base(
            &base_lock_id(&session.offer),
            session.offer.t_kas_refund_secs,
        )?;
        self.board.lock().map_err(mutex_err)?.base_refund_sig = Some(published);
        if session.state == SwapState::KasLocked {
            session.transition("refund_base", SwapState::Refunded)?;
        }
        Ok(RefundReceipt {
            swap_id: session.swap_id.clone(),
            refunded_asset: self.pair.base_asset().into(),
            destination: self.base_address.clone(),
        })
    }
}

fn verify_pair_adaptor(
    pair: SwapPair,
    adaptor: &PairAdaptor,
    signer_pub_hex: &str,
    adaptor_pub_hex: &str,
    msg: &[u8; 32],
) -> Result<()> {
    match (pair, adaptor) {
        (SwapPair::XmrZkas, PairAdaptor::Ed25519(sig)) => ed_verify(
            sig,
            &ed_parse_point(signer_pub_hex)?,
            &ed_parse_point(adaptor_pub_hex)?,
            msg,
        ),
        (_, PairAdaptor::Schnorr(sig)) => verify_adaptor(
            sig,
            &parse_xonly(signer_pub_hex)?,
            &parse_secp_pubkey(adaptor_pub_hex)?,
            msg,
        ),
        _ => Err(SwapError::Crypto("adaptor type does not match pair".into())),
    }
}

fn verify_published(pair: SwapPair, published: &[u8], msg: &[u8; 32], pk_hex: &str) -> Result<()> {
    match pair {
        SwapPair::XmrZkas => {
            let sig: [u8; 64] = published
                .try_into()
                .map_err(|_| SwapError::Crypto("Ed25519 signature must be 64 bytes".into()))?;
            verify_completed(&sig, &ed_parse_point(pk_hex)?, msg)
        }
        _ => {
            let sig: [u8; 64] = published
                .try_into()
                .map_err(|_| SwapError::Crypto("Schnorr signature must be 64 bytes".into()))?;
            verify_bip340(&sig, msg, &parse_xonly(pk_hex)?)
        }
    }
}

fn recover_share(pair: SwapPair, adaptor: &PairAdaptor, published: &[u8]) -> Result<SwapScalar> {
    match (pair, adaptor) {
        (SwapPair::XmrZkas, PairAdaptor::Ed25519(sig)) => {
            let published: [u8; 64] = published
                .try_into()
                .map_err(|_| SwapError::Crypto("Ed25519 signature must be 64 bytes".into()))?;
            let recovered = ed_recover(sig, &published)?;
            scalar_from_ed25519(&recovered)
        }
        (_, PairAdaptor::Schnorr(sig)) => {
            let published: [u8; 64] = published
                .try_into()
                .map_err(|_| SwapError::Crypto("Schnorr signature must be 64 bytes".into()))?;
            let recovered = recover_adaptor_secret(sig, &published)?;
            secp_secret_to_scalar(&recovered)
        }
        _ => Err(SwapError::Crypto(
            "cannot recover share for this pair".into(),
        )),
    }
}

fn verify_recovered_share(pair: SwapPair, share: &SwapScalar, expected_hex: &str) -> Result<()> {
    match pair {
        SwapPair::XmrZkas => {
            let got = ed_point_hex(&pubkey_from_secret(&scalar_from_bytes(share.to_le_bytes())));
            if got != expected_hex {
                return Err(SwapError::Crypto(
                    "extracted maker adaptor share does not match setup".into(),
                ));
            }
        }
        _ => {
            if share.to_secp_pubkey()? != parse_secp_pubkey(expected_hex)? {
                return Err(SwapError::Crypto(
                    "extracted maker adaptor share does not match setup".into(),
                ));
            }
        }
    }
    Ok(())
}

fn adaptor_blob(adaptor: &PairAdaptor) -> Result<String> {
    match adaptor {
        PairAdaptor::Schnorr(sig) => sig.to_hex_blob(),
        PairAdaptor::Ed25519(sig) => {
            serde_json::to_string(sig).map_err(|e| SwapError::Crypto(e.to_string()))
        }
    }
}

fn role_label(role: SwapRole) -> &'static str {
    match role {
        SwapRole::Maker => "maker",
        SwapRole::Taker => "taker",
    }
}

fn quote_lock_id(offer: &SwapOffer) -> String {
    format!("{}-zkas", offer.offer_id)
}

fn base_lock_id(offer: &SwapOffer) -> String {
    format!(
        "{}-{}",
        offer.offer_id,
        offer.pair.base_asset().to_ascii_lowercase()
    )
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

fn scalar_from_ed25519(scalar: &EdScalar) -> Result<SwapScalar> {
    // Adaptor shares are generated as 252-bit swap scalars, so a recovered
    // secret must already fit that range. Live XMR↔ZKAS needs a reviewed
    // cross-curve proof; this mapping is local-simulation only.
    SwapScalar::from_le_bytes(scalar.to_bytes())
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

fn setups(board: &Arc<Mutex<PairBoard>>) -> Result<(PairPublicSetup, PairPublicSetup)> {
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
