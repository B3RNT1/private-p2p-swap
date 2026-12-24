//! In-process local-simulation ledger for KAS and ZKAS balances and locks.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use zovereign_core::{Result, SwapError};

use crate::pallas_lock::SharedNoteLock;

#[derive(Clone, Debug)]
pub struct KasLock {
    pub lock_id: String,
    pub owner: String,
    pub amount: u64,
    pub locked_at: u64,
    pub claimed: bool,
    pub refunded: bool,
}

#[derive(Clone, Debug)]
pub struct ZkasLock {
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
    kas: HashMap<String, u64>,
    zkas: HashMap<String, u64>,
    kas_locks: HashMap<String, KasLock>,
    zkas_locks: HashMap<String, ZkasLock>,
}

/// Shared simulated ledger. Time is advanced explicitly so refund demos do not sleep.
#[derive(Clone, Debug, Default)]
pub struct LocalSimLedger {
    inner: Arc<Mutex<LedgerInner>>,
}

impl LocalSimLedger {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn now(&self) -> u64 {
        self.inner.lock().expect("ledger mutex").now_secs
    }

    pub fn advance_time(&self, secs: u64) {
        let mut inner = self.inner.lock().expect("ledger mutex");
        inner.now_secs = inner.now_secs.saturating_add(secs);
    }

    pub fn credit_kas(&self, address: &str, amount: u64) {
        let mut inner = self.inner.lock().expect("ledger mutex");
        *inner.kas.entry(address.to_string()).or_insert(0) += amount;
    }

    pub fn credit_zkas(&self, address: &str, amount: u64) {
        let mut inner = self.inner.lock().expect("ledger mutex");
        *inner.zkas.entry(address.to_string()).or_insert(0) += amount;
    }

    pub fn kas_balance(&self, address: &str) -> u64 {
        self.inner
            .lock()
            .expect("ledger mutex")
            .kas
            .get(address)
            .copied()
            .unwrap_or(0)
    }

    pub fn zkas_balance(&self, address: &str) -> u64 {
        self.inner
            .lock()
            .expect("ledger mutex")
            .zkas
            .get(address)
            .copied()
            .unwrap_or(0)
    }

    pub fn lock_kas(&self, lock_id: &str, owner: &str, amount: u64) -> Result<()> {
        let mut inner = self.inner.lock().expect("ledger mutex");
        let bal = inner.kas.get(owner).copied().unwrap_or(0);
        if bal < amount {
            return Err(SwapError::Ledger(format!(
                "insufficient KAS for {owner}: have {bal}, need {amount}"
            )));
        }
        inner.kas.insert(owner.to_string(), bal - amount);
        let locked_at = inner.now_secs;
        inner.kas_locks.insert(
            lock_id.to_string(),
            KasLock {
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

    pub fn lock_zkas(
        &self,
        lock_id: &str,
        owner: &str,
        amount: u64,
        note: SharedNoteLock,
    ) -> Result<()> {
        let mut inner = self.inner.lock().expect("ledger mutex");
        let bal = inner.zkas.get(owner).copied().unwrap_or(0);
        if bal < amount {
            return Err(SwapError::Ledger(format!(
                "insufficient ZKAS for {owner}: have {bal}, need {amount}"
            )));
        }
        inner.zkas.insert(owner.to_string(), bal - amount);
        let locked_at = inner.now_secs;
        inner.zkas_locks.insert(
            lock_id.to_string(),
            ZkasLock {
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

    pub fn kas_lock(&self, lock_id: &str) -> Result<KasLock> {
        self.inner
            .lock()
            .expect("ledger mutex")
            .kas_locks
            .get(lock_id)
            .cloned()
            .ok_or_else(|| SwapError::Ledger(format!("missing KAS lock {lock_id}")))
    }

    pub fn zkas_lock(&self, lock_id: &str) -> Result<ZkasLock> {
        self.inner
            .lock()
            .expect("ledger mutex")
            .zkas_locks
            .get(lock_id)
            .cloned()
            .ok_or_else(|| SwapError::Ledger(format!("missing ZKAS lock {lock_id}")))
    }

    pub fn claim_kas(&self, lock_id: &str, dest: &str) -> Result<u64> {
        let mut inner = self.inner.lock().expect("ledger mutex");
        let lock = inner
            .kas_locks
            .get_mut(lock_id)
            .ok_or_else(|| SwapError::Ledger(format!("missing KAS lock {lock_id}")))?;
        if lock.claimed || lock.refunded {
            return Err(SwapError::Ledger("KAS lock already spent".into()));
        }
        lock.claimed = true;
        let amount = lock.amount;
        *inner.kas.entry(dest.to_string()).or_insert(0) += amount;
        Ok(amount)
    }

    pub fn refund_kas(&self, lock_id: &str, timeout_secs: u64) -> Result<u64> {
        let mut inner = self.inner.lock().expect("ledger mutex");
        let now = inner.now_secs;
        let lock = inner
            .kas_locks
            .get_mut(lock_id)
            .ok_or_else(|| SwapError::Ledger(format!("missing KAS lock {lock_id}")))?;
        if lock.claimed || lock.refunded {
            return Err(SwapError::Ledger("KAS lock already spent".into()));
        }
        if now < lock.locked_at.saturating_add(timeout_secs) {
            return Err(SwapError::TimeoutNotElapsed("KAS refund".into()));
        }
        lock.refunded = true;
        let amount = lock.amount;
        let owner = lock.owner.clone();
        *inner.kas.entry(owner).or_insert(0) += amount;
        Ok(amount)
    }

    pub fn claim_zkas(&self, lock_id: &str, dest: &str) -> Result<u64> {
        let mut inner = self.inner.lock().expect("ledger mutex");
        let lock = inner
            .zkas_locks
            .get_mut(lock_id)
            .ok_or_else(|| SwapError::Ledger(format!("missing ZKAS lock {lock_id}")))?;
        if lock.claimed || lock.refunded {
            return Err(SwapError::Ledger("ZKAS lock already spent".into()));
        }
        lock.claimed = true;
        let amount = lock.amount;
        *inner.zkas.entry(dest.to_string()).or_insert(0) += amount;
        Ok(amount)
    }

    pub fn refund_zkas(&self, lock_id: &str, timeout_secs: u64) -> Result<u64> {
        let mut inner = self.inner.lock().expect("ledger mutex");
        let now = inner.now_secs;
        let lock = inner
            .zkas_locks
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
        *inner.zkas.entry(owner).or_insert(0) += amount;
        Ok(amount)
    }
}
