use std::collections::BTreeMap;
use std::num::NonZeroU64;

use bytes::Bytes;
use open_shen_protobuf::Message;
use tokio::time::Instant;

use crate::kv::{Kv, KvError, Revision, StateKv};
use crate::proto::LeaseBin;

/// The state bucket's incarnation, then the fence key's revision: a later takeover ranks higher.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LeaseTerm {
    incarnation: u64,
    revision: NonZeroU64,
}

impl LeaseTerm {
    /// The all-in-one's only term, since nothing ever takes a partition from it.
    pub const LOCAL: Self = Self { incarnation: 0, revision: NonZeroU64::MIN };
}

/// One held key, kept by renewing it within the bucket's ttl; an owner that dies lets it expire.
#[derive(Debug)]
pub struct Lease {
    key: String,
    owner: String,
    revision: Revision,
}

impl Lease {
    pub fn key(&self) -> &str {
        &self.key
    }
}

/// A partition owner's right to write its state, refused by `StateKv` after a takeover.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tenure {
    fence_key: Option<String>,
    term: LeaseTerm,
}

impl Tenure {
    /// The all-in-one's tenure: nothing takes over, so its writes go unchecked.
    pub const LOCAL: Self = Self { fence_key: None, term: LeaseTerm::LOCAL };

    pub fn term(&self) -> LeaseTerm {
        self.term
    }

    /// False once the bucket was recreated or another takeover moved our fence key.
    pub(crate) fn is_current(&self, incarnation: u64, fences: &BTreeMap<String, Revision>) -> bool {
        let Some((key, revision)) = self.fence() else {
            return true;
        };

        self.term.incarnation == incarnation && fences.get(key) == Some(&revision)
    }

    pub(crate) fn fence(&self) -> Option<(&str, Revision)> {
        let key = self.fence_key.as_deref()?;

        Some((key, Revision(self.term.revision)))
    }
}

/// The newest term seen for one lease, so an answer from a fenced owner is dropped.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fence {
    newest: Option<LeaseTerm>,
}

impl Fence {
    /// False for a term older than one already admitted.
    pub fn admit(&mut self, term: LeaseTerm) -> bool {
        if self.newest > Some(term) {
            return false;
        }
        self.newest = Some(term);

        true
    }
}

impl Kv {
    /// `None` while another owner holds `key`.
    pub async fn acquire(&self, key: &str, owner: &str) -> Result<Option<Lease>, KvError> {
        let revision = match self.create(key, lease_value(owner)).await {
            Ok(revision) => revision,
            Err(KvError::Exists) => return Ok(None),
            Err(error) => return Err(error),
        };

        Ok(Some(Lease {
            key: key.to_owned(),
            owner: owner.to_owned(),
            revision,
        }))
    }

    /// Fails with `Conflict` once the lease expired or another owner took it.
    pub async fn renew(&self, lease: &mut Lease) -> Result<(), KvError> {
        let value = lease_value(&lease.owner);
        lease.revision = self.update(&lease.key, value, lease.revision).await?;

        Ok(())
    }

    /// A lease already lost is not an error.
    pub async fn release(&self, lease: Lease) -> Result<(), KvError> {
        match self.delete(&lease.key, Some(lease.revision)).await {
            Ok(_) | Err(KvError::Conflict) => Ok(()),
            Err(error) => Err(error),
        }
    }
}

impl StateKv {
    /// Bumps `lease`'s fence key, fencing off every earlier owner's writes; `leases` holds `lease`.
    pub async fn take_over(&self, leases: &Kv, lease: &mut Lease) -> Result<Tenure, KvError> {
        // The key names the bucket's incarnation, so a tenure never outlives a recreated bucket.
        let incarnation = self.backend.incarnation().await?;
        let fence_key = format!("fence.{incarnation}.{}", lease.key);
        // Renewed first, so an owner whose lease expired can't fence out the one that took it.
        let renewed = Instant::now();
        leases.renew(lease).await?;

        let value = lease_value(&lease.owner);
        let revision = match self.backend.get(&fence_key).await? {
            Some(entry) => {
                self.backend
                    .update(&fence_key, value, entry.revision)
                    .await?
            }
            None => self.backend.create(&fence_key, value).await?,
        };
        let late = leases.ttl().is_some_and(|ttl| renewed.elapsed() >= ttl / 2);
        if late || self.backend.incarnation().await? != incarnation {
            return Err(KvError::Fenced);
        }

        let term = LeaseTerm { incarnation, revision: revision.0 };

        Ok(Tenure { fence_key: Some(fence_key), term })
    }

    /// Changes every time the bucket is recreated.
    pub(crate) async fn incarnation(&self) -> Result<u64, KvError> {
        self.backend.incarnation().await
    }
}

fn lease_value(owner: &str) -> Bytes {
    let lease = LeaseBin { owner: owner.to_owned(), ..LeaseBin::default() };

    Bytes::from(lease.encode_to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term(incarnation: u64, revision: u64) -> LeaseTerm {
        LeaseTerm {
            incarnation,
            revision: NonZeroU64::new(revision).unwrap(),
        }
    }

    #[test]
    fn a_fence_refuses_a_term_older_than_one_it_admitted() {
        let mut fence = Fence::default();

        assert!(fence.admit(term(0, 5)));
        assert!(fence.admit(term(0, 5)));
        assert!(!fence.admit(term(0, 4)));
        assert!(fence.admit(term(0, 9)));
        assert!(!fence.admit(term(0, 5)));
    }

    fn tenure(incarnation: u64, revision: u64) -> Tenure {
        let fence_key = Some(format!("fence.{incarnation}.lease.mail.0"));

        Tenure { fence_key, term: term(incarnation, revision) }
    }

    #[test]
    fn a_tenure_is_current_only_while_its_incarnation_and_fence_revision_hold() {
        let fences = |revision: u64| {
            let key = "fence.2.lease.mail.0".to_owned();
            BTreeMap::from([(key, Revision::from_sequence(revision))])
        };

        assert!(tenure(2, 5).is_current(2, &fences(5)));
        assert!(!tenure(1, 5).is_current(2, &fences(5)));
        assert!(!tenure(2, 5).is_current(2, &fences(7)));
        assert!(!tenure(2, 5).is_current(2, &BTreeMap::new()));
        assert!(Tenure::LOCAL.is_current(2, &BTreeMap::new()));
    }

    #[test]
    fn a_recreated_bucket_outranks_every_term_of_the_one_before() {
        let mut fence = Fence::default();

        assert!(fence.admit(term(1, 900)));
        assert!(fence.admit(term(2, 3)));
        assert!(!fence.admit(term(1, 901)));
    }
}
