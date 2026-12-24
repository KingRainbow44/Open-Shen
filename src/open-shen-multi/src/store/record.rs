//! Write-through edits of a cached record, edited again when someone else stored it first.

use open_shen_protobuf::Message;
use tracing::debug;

use crate::store::blobs::{BlobKind, BlobStore, StoreError, Versioned};
use crate::store::slots::SlotGuard;

/// Saves tried for one edit while other writers keep getting there first.
pub(crate) const MAX_SAVES: u32 = 3;

/// A record kept in `multi_blob` and cached in slots.
pub(crate) trait Stored: Clone + PartialEq {
    type Bin: Message + Default;
    const KIND: BlobKind;

    fn to_bin(&self) -> Self::Bin;
    fn from_bin(bin: Self::Bin) -> Self;
}

impl BlobStore {
    pub(crate) async fn load_record<T: Stored>(
        &self,
        (owner, key): (u32, u32),
    ) -> Result<Versioned<T>, StoreError> {
        let stored = self.load::<T::Bin>(T::KIND, owner, key).await?;

        Ok(Versioned {
            value: T::from_bin(stored.value),
            version: stored.version,
        })
    }

    /// The slot takes `value` only once dbgate stored it. A stale or unanswered save evicts it.
    pub(crate) async fn save_record<T: Stored>(
        &self,
        (owner, key): (u32, u32),
        guard: &mut SlotGuard<T>,
        value: T,
    ) -> Result<(), StoreError> {
        let stored = guard.state.as_ref().expect("a locked slot is loaded");
        if stored.value == value {
            return Ok(());
        }

        let mut versioned = Versioned { value: value.to_bin(), version: stored.version };
        if let Err(error) = self.save(T::KIND, owner, key, &mut versioned).await {
            // Without an answer dbgate may still write it, so our version can't be trusted.
            if matches!(error, StoreError::Stale { .. } | StoreError::Broker(_)) {
                guard.state = None;
            }
            return Err(error);
        }

        guard.state = Some(Versioned { value, version: versioned.version });

        Ok(())
    }

    /// Saves what `edit` makes of the record. A refusal of `edit` saves nothing.
    ///
    /// `edit` runs again on the reloaded record when another writer stored it first.
    pub(crate) async fn edit_record<T: Stored, R, E>(
        &self,
        row: (u32, u32),
        guard: &mut SlotGuard<T>,
        edit: impl Fn(&mut T) -> Result<R, E>,
    ) -> Result<Result<R, E>, StoreError> {
        let mut left = MAX_SAVES;
        loop {
            let stored = guard.state.as_ref().expect("a locked slot is loaded");
            let mut value = stored.value.clone();
            let edited = match edit(&mut value) {
                Ok(edited) => edited,
                Err(refused) => return Ok(Err(refused)),
            };

            left -= 1;
            match self.save_record(row, guard, value).await {
                Ok(()) => return Ok(Ok(edited)),
                Err(error @ StoreError::Stale { .. }) if left > 0 => {
                    debug!("someone else stored it first, editing again: {error}");
                    guard.state = Some(self.load_record(row).await?);
                }
                Err(error) => return Err(error),
            }
        }
    }
}
