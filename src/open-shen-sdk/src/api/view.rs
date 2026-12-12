use open_shen_data::AccountRow;
use open_shen_types::UnixMillis;
use serde::Serialize;

use crate::accounts::{BanUntil, IssuedToken, Standing, standing};

/// The account as the website shows it.
#[derive(Debug, Serialize)]
pub struct AccountView {
    pub id: u32,
    pub username: String,
    /// False for a social sign-in's generated name until the player renames it.
    pub username_chosen: bool,
    pub email: Option<String>,
    pub email_verified: bool,
    /// False for an account made by a social sign-in that never set one.
    pub has_password: bool,
    pub created_at_ms: u64,
    pub ban: Option<BanView>,
    pub deletion: Option<DeletionView>,
}

#[derive(Debug, Serialize)]
pub struct BanView {
    pub permanent: bool,
    pub until_ms: Option<u64>,
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct DeletionView {
    pub deleted_at_ms: u64,
    pub purge_after_ms: u64,
}

#[derive(Debug, Serialize)]
pub struct SessionView {
    pub token: String,
    pub expires_at_ms: u64,
}

/// The answer of every route that signs the player in.
#[derive(Debug, Serialize)]
pub struct SignedIn {
    pub account: AccountView,
    pub session: SessionView,
}

impl AccountView {
    /// A ban whose end has passed shows as none.
    pub fn new(row: &AccountRow, now: UnixMillis) -> Self {
        let (ban, deletion) = match standing(row, now) {
            Standing::Active => (None, None),
            Standing::Banned { until, reason } => (Some(BanView::new(until, reason)), None),
            Standing::Deleted { purge_after } => {
                let deleted_at = row.deleted_at.unwrap_or_default();
                let deletion = DeletionView {
                    deleted_at_ms: deleted_at.0,
                    purge_after_ms: purge_after.0,
                };
                (None, Some(deletion))
            }
        };

        Self {
            id: row.id.0,
            username: row.username.clone(),
            username_chosen: row.username_chosen,
            email: row.email.clone(),
            email_verified: row.email.is_some() && row.email_verified_at.is_some(),
            has_password: !row.password_hash.is_empty(),
            created_at_ms: row.created_at.0,
            ban,
            deletion,
        }
    }
}

impl BanView {
    fn new(until: BanUntil, reason: String) -> Self {
        let (permanent, until_ms) = match until {
            BanUntil::Permanent => (true, None),
            BanUntil::At(at) => (false, Some(at.0)),
        };
        Self { permanent, until_ms, reason }
    }
}

impl From<&IssuedToken> for SessionView {
    fn from(issued: &IssuedToken) -> Self {
        Self {
            token: issued.secret.expose().to_owned(),
            expires_at_ms: issued.expires_at.0,
        }
    }
}

impl SignedIn {
    pub fn new(row: &AccountRow, session: &IssuedToken, now: UnixMillis) -> Self {
        Self {
            account: AccountView::new(row, now),
            session: session.into(),
        }
    }
}
