use std::num::NonZeroU32;

use open_shen_types::UnixMillis;

use super::mailbox::NewMail;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct GlobalMailId(pub(crate) NonZeroU32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Window {
    NotYet,
    Open,
    Closed,
}

/// One stored global mail; a mailbox copies it once while its window is open.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GlobalMail {
    pub(crate) id: GlobalMailId,
    pub(crate) mail: NewMail,
    pub(crate) begin_at: UnixMillis,
    pub(crate) end_at: UnixMillis,
    /// Accounts created at or after it never receive the mail, as the official per-uid send.
    pub(crate) created_before: UnixMillis,
    pub(crate) revoked: bool,
}

impl GlobalMail {
    pub(crate) fn admits(&self, created: UnixMillis) -> bool {
        created < self.created_before
    }

    /// The copy a mailbox takes at `now`; it expires with the window, as official `expire_time`.
    pub(crate) fn copy_at(&self, now: UnixMillis) -> NewMail {
        NewMail {
            lifetime: self.end_at.saturating_since(now),
            ..self.mail.clone()
        }
    }

    pub(crate) fn window(&self, now: UnixMillis) -> Window {
        if now < self.begin_at {
            Window::NotYet
        } else if now < self.end_at {
            Window::Open
        } else {
            Window::Closed
        }
    }
}

/// Above `highest_seen`, revoked tombstones included, and never behind the clock in seconds.
pub(crate) fn next_id(highest_seen: u32, now: UnixMillis) -> Option<GlobalMailId> {
    let clock = u32::try_from(now.as_secs()).unwrap_or(u32::MAX);
    let next = highest_seen.checked_add(1)?.max(clock);
    NonZeroU32::new(next).map(GlobalMailId)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::time::Duration;

    use super::*;
    use crate::mail::mailbox::MailSource;
    use crate::mail::mailbox::tests::{NOW, item, new_mail};

    pub(crate) fn global(id: u32, begin_at: UnixMillis, end_at: UnixMillis) -> GlobalMail {
        let id = GlobalMailId(NonZeroU32::new(id).unwrap());
        GlobalMail {
            id,
            mail: NewMail {
                source: MailSource::Global(id),
                ..new_mail(vec![item(201, 1)])
            },
            begin_at,
            end_at,
            created_before: NOW,
            revoked: false,
        }
    }

    #[test]
    fn the_window_includes_its_begin_and_excludes_its_end() {
        let end = NOW.saturating_add(Duration::from_secs(60));
        let mail = global(1, NOW, end);
        assert_eq!(mail.window(UnixMillis(NOW.0 - 1)), Window::NotYet);
        assert_eq!(mail.window(NOW), Window::Open);
        assert_eq!(mail.window(UnixMillis(end.0 - 1)), Window::Open);
        assert_eq!(mail.window(end), Window::Closed);
    }

    #[test]
    fn only_accounts_created_before_the_filter_are_admitted() {
        let mail = global(1, NOW, NOW);
        assert!(mail.admits(UnixMillis(NOW.0 - 1)));
        assert!(!mail.admits(NOW));
    }

    #[test]
    fn global_ids_follow_the_clock_and_never_repeat() {
        let at = UnixMillis(1_800_000_000_500);
        assert_eq!(next_id(0, at).unwrap().0.get(), 1_800_000_000);
        assert_eq!(next_id(1_800_000_000, at).unwrap().0.get(), 1_800_000_001);
        assert_eq!(next_id(1_800_000_005, at).unwrap().0.get(), 1_800_000_006);
        assert_eq!(next_id(u32::MAX, at), None);
    }
}
