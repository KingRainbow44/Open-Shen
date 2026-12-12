use open_shen_data::{AccountRow, BAN_PERMANENT};
use open_shen_types::UnixMillis;

use super::AccountChange;

/// Stored as `banned_until`, with `BAN_PERMANENT` for `Permanent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BanUntil {
    Permanent,
    At(UnixMillis),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    Active,
    Banned { until: BanUntil, reason: String },
    Deleted { purge_after: UnixMillis },
}

impl BanUntil {
    pub(crate) fn stored(self) -> UnixMillis {
        match self {
            Self::Permanent => BAN_PERMANENT,
            Self::At(at) => at,
        }
    }
}

/// A ban whose time has passed reads as `Active`.
///
/// Deletion wins over a ban.
pub(crate) fn standing(row: &AccountRow, now: UnixMillis) -> Standing {
    if row.deleted_at.is_some() {
        let purge_after = row.purge_after.unwrap_or_default();
        return Standing::Deleted { purge_after };
    }

    let until = match row.banned_until {
        Some(BAN_PERMANENT) => BanUntil::Permanent,
        Some(at) if at > now => BanUntil::At(at),
        _ => return Standing::Active,
    };
    let reason = row.ban_reason.clone().unwrap_or_default();

    Standing::Banned { until, reason }
}

/// Whether `row` still carries `change`.
///
/// Another sdk may undo a ban or delete before our read.
pub(crate) fn still_shows(row: &AccountRow, change: AccountChange, now: UnixMillis) -> bool {
    match change {
        AccountChange::Permissions => true,
        AccountChange::Banned => row.banned_until.is_some_and(|until| until > now),
        AccountChange::Deleted => row.deleted_at.is_some(),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::{AccountId, PermissionSet};

    use super::*;

    fn row() -> AccountRow {
        AccountRow {
            id: AccountId(1),
            username: "traveler".into(),
            email: None,
            password_hash: String::new(),
            permissions: PermissionSet::empty(),
            banned_until: None,
            ban_reason: None,
            deleted_at: None,
            purge_after: None,
            created_at: UnixMillis(0),
            updated_at: UnixMillis(0),
            password_changed_at: UnixMillis(0),
            country: String::new(),
            email_verified_at: None,
            username_chosen: true,
        }
    }

    fn banned(until: UnixMillis) -> AccountRow {
        AccountRow {
            banned_until: Some(until),
            ban_reason: Some("cheating".into()),
            ..row()
        }
    }

    #[test]
    fn an_expired_ban_reads_as_active() {
        let account = banned(UnixMillis(1_000));
        assert_eq!(
            standing(&account, UnixMillis(999)),
            Standing::Banned {
                until: BanUntil::At(UnixMillis(1_000)),
                reason: "cheating".into()
            }
        );
        assert_eq!(standing(&account, UnixMillis(1_000)), Standing::Active);
        assert_eq!(standing(&row(), UnixMillis(1_000)), Standing::Active);
    }

    #[test]
    fn a_permanent_ban_never_expires() {
        let account = banned(BAN_PERMANENT);
        assert_eq!(
            standing(&account, UnixMillis(u64::MAX)),
            Standing::Banned {
                until: BanUntil::Permanent,
                reason: "cheating".into()
            }
        );
        assert_eq!(BanUntil::Permanent.stored(), BAN_PERMANENT);
        assert_eq!(BanUntil::At(UnixMillis(5)).stored(), UnixMillis(5));
    }

    #[test]
    fn deletion_wins_over_a_ban() {
        let account = AccountRow {
            deleted_at: Some(UnixMillis(10)),
            purge_after: Some(UnixMillis(20)),
            ..banned(BAN_PERMANENT)
        };
        assert_eq!(
            standing(&account, UnixMillis(15)),
            Standing::Deleted { purge_after: UnixMillis(20) }
        );
    }

    #[test]
    fn only_a_row_that_still_carries_a_ban_or_delete_shows_it() {
        let now = UnixMillis(1_000);
        assert!(still_shows(
            &banned(BAN_PERMANENT),
            AccountChange::Banned,
            now
        ));
        assert!(still_shows(
            &banned(UnixMillis(1_001)),
            AccountChange::Banned,
            now
        ));
        assert!(!still_shows(&banned(now), AccountChange::Banned, now));
        assert!(!still_shows(&row(), AccountChange::Banned, now));
        let deleted = AccountRow { deleted_at: Some(UnixMillis(10)), ..row() };
        assert!(still_shows(&deleted, AccountChange::Deleted, now));
        assert!(!still_shows(&row(), AccountChange::Deleted, now));
        assert!(still_shows(&row(), AccountChange::Permissions, now));
    }
}
