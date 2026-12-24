//! In-process local-simulation ledger for a generic base asset and ZKAS.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use zovereign_core::{Result, SwapError};
use zovereign_engine_kas_zkas::pallas_lock::SharedNoteLock;

#[derive(Clone, Debug)]
pub struct AssetLock {
    pub lock_id: String,
    pub owner: String,
    pub amount: u64,
    pub locked_at: u64,
    pub claimed: bool,
    pub refunded: bool,
}

#[derive(Clone, Debug)]
pub struct QuoteLock {
    pub lock_id: String,
    pub owner: String,
    pub amount: u64,
    pub locked_at: u64,
    pub note: SharedNoteLock,
    pub claimed: bool,
    pub refunded: bool,
}

#[derive(Debug, Default)]
struct LedgerInner {
    now_secs: u64,
    base: HashMap<String, u64>,
    quote: HashMap<String, u64>,
    base_locks: HashMap<String, AssetLock>,
    quote_locks: HashMap<String, QuoteLock>,
}

/// Shared simulated ledger. Time is advanced explicitly so refund demos do not sleep.
#[derive(Clone, Debug, Default)]
pub struct PairLedger {
    inner: Arc<Mutex<LedgerInner>>,
}

impl PairLedger {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn advance_time(&self, secs: u64) {
        let mut inner = self.inner.lock().expect("ledger mutex");
        inner.now_secs = inner.now_secs.saturating_add(secs);
    }

    pub fn credit_base(&self, address: &str, amount: u64) {
        let mut inner = self.inner.lock().expect("ledger mutex");
        *inner.base.entry(address.to_string()).or_insert(0) += amount;
    }

    pub fn credit_quote(&self, address: &str, amount: u64) {
        let mut inner = self.inner.lock().expect("ledger mutex");
        *inner.quote.entry(address.to_string()).or_insert(0) += amount;
    }

    pub fn base_balance(&self, address: &str) -> u64 {
        self.inner
            .lock()
            .expect("ledger mutex")
            .base
            .get(address)
            .copied()
            .unwrap_or(0)
    }

    pub fn quote_balance(&self, address: &str) -> u64 {
        self.inner
            .lock()
            .expect("ledger mutex")
            .quote
            .get(address)
            .copied()
            .unwrap_or(0)
    }

    pub fn lock_base(&self, lock_id: &str, owner: &str, amount: u64) -> Result<()> {
        let mut inner = self.inner.lock().expect("ledger mutex");
        let bal = inner.base.get(owner).copied().unwrap_or(0);
        if bal < amount {
            return Err(SwapError::Ledger(format!(
                "insufficient base asset for {owner}: have {bal}, need {amount}"
            )));
        }
        inner.base.insert(owner.to_string(), bal - amount);
        let locked_at = inner.now_secs;
        inner.base_locks.insert(
            lock_id.to_string(),
            AssetLock {
                lock_id: lock_id.to_string(),
                owner: owner.to_string(),
                amount,
                locked_at,
                claimed: false,
                refunded: false,
            },
        );
        Ok(())
    }

    pub fn lock_quote(
        &self,
        lock_id: &str,
        owner: &str,
        amount: u64,
        note: SharedNoteLock,
    ) -> Result<()> {
        let mut inner = self.inner.lock().expect("ledger mutex");
        let bal = inner.quote.get(owner).copied().unwrap_or(0);
        if bal < amount {
            return Err(SwapError::Ledger(format!(
                "insufficient ZKAS for {owner}: have {bal}, need {amount}"
            )));
        }
        inner.quote.insert(owner.to_string(), bal - amount);
        let locked_at = inner.now_secs;
        inner.quote_locks.insert(
            lock_id.to_string(),
            QuoteLock {
                lock_id: lock_id.to_string(),
                owner: owner.to_string(),
                amount,
                locked_at,
                note,
                claimed: false,
                refunded: false,
            },
        );
        Ok(())
    }

    pub fn base_lock(&self, lock_id: &str) -> Result<AssetLock> {
        self.inner
            .lock()
            .expect("ledger mutex")
            .base_locks
            .get(lock_id)
            .cloned()
            .ok_or_else(|| SwapError::Ledger(format!("missing base lock {lock_id}")))
    }

    pub fn quote_lock(&self, lock_id: &str) -> Result<QuoteLock> {
        self.inner
            .lock()
            .expect("ledger mutex")
            .quote_locks
            .get(lock_id)
            .cloned()
            .ok_or_else(|| SwapError::Ledger(format!("missing ZKAS lock {lock_id}")))
    }

    pub fn claim_base(&self, lock_id: &str, dest: &str) -> Result<u64> {
        let mut inner = self.inner.lock().expect("ledger mutex");
        let lock = inner
            .base_locks
            .get_mut(lock_id)
            .ok_or_else(|| SwapError::Ledger(format!("missing base lock {lock_id}")))?;
        if lock.claimed || lock.refunded {
            return Err(SwapError::Ledger("base lock already spent".into()));
        }
        lock.claimed = true;
        let amount = lock.amount;
        *inner.base.entry(dest.to_string()).or_insert(0) += amount;
        Ok(amount)
    }

    pub fn refund_base(&self, lock_id: &str, timeout_secs: u64) -> Result<u64> {
        let mut inner = self.inner.lock().expect("ledger mutex");
        let now = inner.now_secs;
        let lock = inner
            .base_locks
            .get_mut(lock_id)
            .ok_or_else(|| SwapError::Ledger(format!("missing base lock {lock_id}")))?;
        if lock.claimed || lock.refunded {
            return Err(SwapError::Ledger("base lock already spent".into()));
        }
        if now < lock.locked_at.saturating_add(timeout_secs) {
            return Err(SwapError::TimeoutNotElapsed("base refund".into()));
        }
        lock.refunded = true;
        let amount = lock.amount;
        let owner = lock.owner.clone();
        *inner.base.entry(owner).or_insert(0) += amount;
        Ok(amount)
    }

    pub fn claim_quote(&self, lock_id: &str, dest: &str) -> Result<u64> {
        let mut inner = self.inner.lock().expect("ledger mutex");
        let lock = inner
            .quote_locks
            .get_mut(lock_id)
            .ok_or_else(|| SwapError::Ledger(format!("missing ZKAS lock {lock_id}")))?;
        if lock.claimed || lock.refunded {
            return Err(SwapError::Ledger("ZKAS lock already spent".into()));
        }
        lock.claimed = true;
        let amount = lock.amount;
        *inner.quote.entry(dest.to_string()).or_insert(0) += amount;
        Ok(amount)
    }

    pub fn refund_quote(&self, lock_id: &str, timeout_secs: u64) -> Result<u64> {
        let mut inner = self.inner.lock().expect("ledger mutex");
        let now = inner.now_secs;
        let lock = inner
            .quote_locks
            .get_mut(lock_id)
            .ok_or_else(|| SwapError::Ledger(format!("missing ZKAS lock {lock_id}")))?;
        if lock.claimed || lock.refunded {
            return Err(SwapError::Ledger("ZKAS lock already spent".into()));
        }
        if now < lock.locked_at.saturating_add(timeout_secs) {
            return Err(SwapError::TimeoutNotElapsed("ZKAS refund".into()));
        }
        lock.refunded = true;
        let amount = lock.amount;
        let owner = lock.owner.clone();
        *inner.quote.entry(owner).or_insert(0) += amount;
        Ok(amount)
    }

    /// Record a remote lock observed over the P2P protocol without moving local funds.
    pub fn observe_remote_base(&self, lock_id: &str, owner: &str, amount: u64) {
        let mut inner = self.inner.lock().expect("ledger mutex");
        let locked_at = inner.now_secs;
        inner
            .base_locks
            .entry(lock_id.to_string())
            .or_insert(AssetLock {
                lock_id: lock_id.to_string(),
                owner: owner.to_string(),
                amount,
                locked_at,
                claimed: false,
                refunded: false,
            });
    }

    pub fn observe_remote_quote(
        &self,
        lock_id: &str,
        owner: &str,
        amount: u64,
        note: SharedNoteLock,
    ) {
        let mut inner = self.inner.lock().expect("ledger mutex");
        let locked_at = inner.now_secs;
        inner
            .quote_locks
            .entry(lock_id.to_string())
            .or_insert(QuoteLock {
                lock_id: lock_id.to_string(),
                owner: owner.to_string(),
                amount,
                locked_at,
                note,
                claimed: false,
                refunded: false,
            });
    }
}
