use crate::{DataError, MAX_SAFE_INTEGER, Result, SqliteRepository};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
use tokio::sync::RwLock;

pub struct StoreHandle {
    pub repository: SqliteRepository,
    pub gate: RwLock<()>,
    pub closing: AtomicBool,
}

fn stores() -> &'static Mutex<HashMap<u64, Arc<StoreHandle>>> {
    static STORES: OnceLock<Mutex<HashMap<u64, Arc<StoreHandle>>>> = OnceLock::new();
    STORES.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn insert(repository: SqliteRepository) -> Result<u64> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = next_id(&NEXT)?;
    stores()
        .lock()
        .map_err(|_| DataError::new("internal_error", "Native handle registry is unavailable"))?
        .insert(
            id,
            Arc::new(StoreHandle {
                repository,
                gate: RwLock::new(()),
                closing: AtomicBool::new(false),
            }),
        );
    Ok(id)
}

fn next_id(counter: &AtomicU64) -> Result<u64> {
    counter
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |next| {
            if next <= MAX_SAFE_INTEGER {
                Some(next + 1)
            } else {
                None
            }
        })
        .map_err(|_| DataError::new("internal_error", "Native handle space is exhausted"))
}

pub fn get(id: u64) -> Result<Arc<StoreHandle>> {
    stores()
        .lock()
        .map_err(|_| DataError::new("internal_error", "Native handle registry is unavailable"))?
        .get(&id)
        .cloned()
        .ok_or_else(|| DataError::new("store_closed", "The store handle is closed or invalid"))
}

pub async fn close(id: u64) -> Result<()> {
    let store = stores()
        .lock()
        .map_err(|_| DataError::new("internal_error", "Native handle registry is unavailable"))?
        .remove(&id)
        .ok_or_else(|| DataError::new("store_closed", "The store handle is closed or invalid"))?;
    store.closing.store(true, Ordering::Release);
    let _exclusive = store.gate.write().await;
    store.repository.close().await
}

impl StoreHandle {
    pub fn ensure_open(&self) -> Result<()> {
        if self.closing.load(Ordering::Acquire) {
            return Err(DataError::new(
                "store_closed",
                "The store handle is closing",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exhausted_handle_counter_does_not_wrap_or_exceed_javascript_safe_integers() {
        let counter = AtomicU64::new(9_007_199_254_740_991);
        assert_eq!(next_id(&counter).unwrap(), 9_007_199_254_740_991);
        assert!(next_id(&counter).is_err());
        assert!(next_id(&counter).is_err());
        assert_eq!(counter.load(Ordering::Relaxed), 9_007_199_254_740_992);
        assert!(next_id(&AtomicU64::new(u64::MAX)).is_err());
    }
}
