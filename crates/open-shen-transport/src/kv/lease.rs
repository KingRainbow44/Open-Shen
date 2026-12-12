use std::num::NonZeroU64;

use bytes::Bytes;
use open_shen_protobuf::Message;

use crate::kv::{Kv, KvError, Revision};
use crate::proto::LeaseBin;

/// The revision a lease's create got: a later owner of the same key always holds a higher one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LeaseTerm(NonZeroU64);

impl LeaseTerm {
    /// The all-in-one's only term, since nothing ever takes a partition from it.
    pub const LOCAL: Self = Self(NonZeroU64::MIN);

    pub const fn get(self) -> u64 {
        self.0.get()
    }
}

/// One held key, kept by renewing it within the bucket's ttl.
///
/// Not released on drop: an owner that dies leaves it to expire.
#[derive(Debug)]
pub struct Lease {
    key: String,
    owner: String,
    term: LeaseTerm,
    revision: Revision,
}

impl Lease {
    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn term(&self) -> LeaseTerm {
        self.term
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
            term: LeaseTerm(revision.0),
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
            Ok(()) | Err(KvError::Conflict) => Ok(()),
            Err(error) => Err(error),
        }
    }
}

fn lease_value(owner: &str) -> Bytes {
    let lease = LeaseBin { owner: owner.to_owned(), ..LeaseBin::default() };

    Bytes::from(lease.encode_to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term(revision: u64) -> LeaseTerm {
        LeaseTerm(NonZeroU64::new(revision).unwrap())
    }

    #[test]
    fn a_fence_refuses_a_term_older_than_one_it_admitted() {
        let mut fence = Fence::default();

        assert!(fence.admit(term(5)));
        assert!(fence.admit(term(5)));
        assert!(!fence.admit(term(4)));
        assert!(fence.admit(term(9)));
        assert!(!fence.admit(term(5)));
    }
}
