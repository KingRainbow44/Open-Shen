//! Operator tokens: the CLI's sign-in, and the signatures a region relays with them.

use std::net::IpAddr;
use std::time::Duration;

use open_shen_data::{AccountRow, TokenKind};
use open_shen_transport::admin::AdminNode;
use open_shen_transport::kv::{Kv, KvError};
use open_shen_transport::{OPERATOR_SKEW, OperatorClaim, OperatorTokenKind};
use open_shen_types::{PermissionNode, PermissionSet, UnixMillis};
use tracing::{debug, warn};
use zeroize::Zeroizing;

use crate::accounts::{AccountError, AccountKey, Accounts, IssuedToken, TokenSecret, check_active};

pub const NONCES_BUCKET: &str = "global_operator_nonces";
/// Past twice `OPERATOR_SKEW`, so a nonce outlives every moment it could be replayed in.
pub const NONCE_TTL: Duration = Duration::from_secs(5 * 60);
const _: () = assert!(NONCE_TTL.as_secs() > 2 * OPERATOR_SKEW.as_secs());

const PERMISSIONS: &str = AdminNode::AccountPermissions.as_str();

/// What a signing account must hold for each operation in `sdk::SIGNED_RPCS`, any one of them.
pub(crate) const SIGNED_NODES: [(&str, &[&str]); 11] = [
    ("account.create", &[AdminNode::AccountCreate.as_str()]),
    (
        "account.set_permissions",
        &[PERMISSIONS, "admin.account.permissions.set"],
    ),
    (
        "account.replace_permissions",
        &[PERMISSIONS, "admin.account.permissions.replace"],
    ),
    ("account.ban", &[AdminNode::AccountBan.as_str()]),
    ("account.unban", &[AdminNode::AccountBan.as_str()]),
    ("account.delete", &[AdminNode::AccountDelete.as_str()]),
    ("account.reactivate", &[AdminNode::AccountDelete.as_str()]),
    ("api_key.create", &[AdminNode::ApiKeyCreate.as_str()]),
    ("api_key.list", &[AdminNode::ApiKeyRead.as_str()]),
    ("api_key.revoke", &[AdminNode::ApiKeyRevoke.as_str()]),
    ("setting.put", &[AdminNode::RegionMaintenance.as_str()]),
];

/// Why a signature didn't make its account the caller.
#[derive(Debug, thiserror::Error)]
pub enum OperatorRefusal {
    #[error("the signature's time is more than a minute from sdk's clock")]
    Skew,
    #[error("the signature matches no live login token of account {0}")]
    BadSignature(u32),
    #[error("the signature was already used")]
    Replayed,
    #[error("sdk cannot record signatures right now")]
    Unavailable,
    #[error("the signing account: {0}")]
    Account(AccountError),
    #[error("sdk could not check the signature: {0}")]
    Internal(String),
}

/// A store or hash failure stays in sdk's log, never in the region's refusal.
impl From<AccountError> for OperatorRefusal {
    fn from(error: AccountError) -> Self {
        match error {
            AccountError::Store(_) | AccountError::Hash(_) => Self::Internal(error.to_string()),
            other => Self::Account(other),
        }
    }
}

/// The nodes `operation` accepts from a signer, none for one sdk never serves signed.
pub(crate) fn signed_nodes(operation: &str) -> &'static [&'static str] {
    let found = SIGNED_NODES.iter().find(|(signed, _)| *signed == operation);
    found.map_or(&[], |(_, nodes)| nodes)
}

/// Whether the set holds a node some signed operation accepts.
fn holds_an_operator_node(permissions: &PermissionSet) -> bool {
    let mut nodes = SIGNED_NODES.iter().flat_map(|(_, nodes)| nodes.iter());
    nodes.any(|node| {
        let node = PermissionNode::parse(node).expect("signed operation nodes are valid nodes");
        permissions.allows(&node)
    })
}

/// The 32 bytes a token's stored hex hash spells, which its signatures are keyed with.
fn stored_key(token_key: &str) -> Option<[u8; 32]> {
    let mut key = [0; 32];
    if token_key.len() != key.len() * 2 {
        return None;
    }

    for (byte, pair) in key.iter_mut().zip(token_key.as_bytes().chunks(2)) {
        let pair = std::str::from_utf8(pair).ok()?;
        *byte = u8::from_str_radix(pair, 16).ok()?;
    }

    Some(key)
}

impl Accounts {
    /// Records every verified nonce in `nonces`, so a replay fails on every sdk sharing it.
    pub fn with_operator_nonces(mut self, nonces: Kv) -> Self {
        self.nonces = Some(nonces);
        self
    }

    /// Signs in by plain password for the admin CLI.
    ///
    /// An account holding no operator node gets the wrong password's answer.
    pub async fn login_operator(
        &self,
        identifier: &str,
        password: &str,
        client: IpAddr,
        now: UnixMillis,
    ) -> Result<(AccountRow, IssuedToken), AccountError> {
        let address = self.reserve_address(client, now)?;

        let password = Zeroizing::new(password.to_owned());
        let Some(account) = self.find(identifier).await? else {
            return Err(self
                .refuse_unknown(identifier, password, address, now)
                .await);
        };

        self.check_password(&account, password, address, now)
            .await?;
        check_active(&account, now)?;
        if !holds_an_operator_node(&account.permissions) {
            debug!(
                "account {} holds no operator node, no operator token",
                account.id
            );
            return Err(AccountError::WrongPassword);
        }

        let ttl = self.ttl.operator;
        let token = self
            .issue_for_password(&account, TokenKind::Operator, ttl, now)
            .await?;
        debug!("account {} signed in as an operator", account.id);

        Ok((account, token))
    }

    /// Ends one operator token.
    ///
    /// An unknown one is already ended.
    pub async fn end_operator(&self, secret: &TokenSecret) -> Result<(), AccountError> {
        let hash = secret.hash();
        self.store
            .take_token(TokenKind::Operator, hash.as_str())
            .await?;

        Ok(())
    }

    /// The signing account, once the claim's time, MAC, nonce and the account's standing pass.
    pub async fn verify_operator(
        &self,
        claim: &OperatorClaim,
        now: UnixMillis,
    ) -> Result<AccountRow, OperatorRefusal> {
        if !claim.within_skew(now) {
            return Err(OperatorRefusal::Skew);
        }

        let kind = match claim.kind {
            OperatorTokenKind::Combo => TokenKind::Combo,
            OperatorTokenKind::Operator => TokenKind::Operator,
        };
        let rows = self.store.live_tokens(claim.account, kind, now).await;
        let rows = rows.map_err(AccountError::from)?;
        let mut keys = rows.iter().filter_map(|row| stored_key(&row.token_key));
        if !keys.any(|key| claim.verify(&key)) {
            return Err(OperatorRefusal::BadSignature(claim.account.0));
        }

        // Spent before standing and permissions, so a refused call can't be replayed either.
        let Some(nonces) = &self.nonces else {
            return Err(OperatorRefusal::Unavailable);
        };
        let nonce = format!("{}.{}", claim.account.0, claim.nonce_hex());
        match nonces.create(&nonce, Default::default()).await {
            Ok(_) => {}
            Err(KvError::Exists) => return Err(OperatorRefusal::Replayed),
            Err(error) => {
                warn!("an operator signature's nonce was not recorded: {error}");
                return Err(OperatorRefusal::Unavailable);
            }
        }

        let row = self.get(AccountKey::Id(claim.account)).await?;
        check_active(&row, now)?;

        Ok(row)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_bootstrap::ConfigDoc;
    use open_shen_data::Store;
    use open_shen_transport::catalogue::sdk;
    use open_shen_transport::{
        Broker, BrokerConfig, Identity, InProcessBus, OperatorKey, Scope, ServerId, ServiceKind,
    };
    use open_shen_types::AccountId;

    use super::*;
    use crate::accounts::{BanUntil, CreateAccount, NewAccountSource};

    const NOW: UnixMillis = UnixMillis(1_795_003_200_000);
    const CLIENT: IpAddr = IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);
    const SUBJECT: &str = "global.sdk.account.ban";
    const BODY: [u8; 2] = [0x08, 0x07];

    async fn store() -> (Arc<Store>, crate::config::SdkConfig) {
        let text = "[sdk]\npassword_transport = \"rsa_or_plain\"\n[sdk.http]\n\
                    listen = \"127.0.0.1:0\"\n[sdk.database]\nurl = \"sqlite::memory:\"\n\
                    [broker]\nkind = \"in_process\"\n";
        let config = crate::load_config(&ConfigDoc::from_parts(text, Vec::new()).unwrap()).unwrap();
        let store = Arc::new(Store::connect(&config.database).await.unwrap());

        (store, config)
    }

    async fn nonces(bus: &InProcessBus) -> Kv {
        let identity = Identity::new(Scope::Global, ServiceKind::Sdk, ServerId::new(1).unwrap());
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        let broker = Broker::in_process(bus, identity.unwrap(), &config);

        Kv::open(&broker, NONCES_BUCKET, Some(NONCE_TTL))
            .await
            .unwrap()
    }

    /// One sdk with an operator `alice` (`admin.account.ban`) and a player `bob`.
    async fn accounts(bus: &InProcessBus) -> Accounts {
        let (store, config) = store().await;
        let accounts = Accounts::new(store, &config, None).with_operator_nonces(nonces(bus).await);
        for (name, set) in [("alice", "admin.account.ban"), ("bob", "command.give")] {
            let new = CreateAccount {
                username: name,
                email: None,
                password: "correct horse",
                permissions: Some(PermissionSet::parse(set).unwrap()),
            };
            accounts
                .create(new, NewAccountSource::Admin, UnixMillis(1))
                .await
                .unwrap();
        }

        accounts
    }

    async fn login(accounts: &Accounts) -> (AccountRow, IssuedToken) {
        accounts
            .login_operator("alice", "correct horse", CLIENT, NOW)
            .await
            .unwrap()
    }

    fn claim(account: AccountId, kind: OperatorTokenKind, token: &str, nonce: u8) -> OperatorClaim {
        claim_at(account, kind, token, nonce, NOW)
    }

    fn claim_at(
        account: AccountId,
        kind: OperatorTokenKind,
        token: &str,
        nonce: u8,
        at: UnixMillis,
    ) -> OperatorClaim {
        let key = OperatorKey::from_token(account, kind, token);
        let proof = key.sign(SUBJECT, "eu", &BODY, at, [nonce; 16]);

        OperatorClaim::new(SUBJECT, "eu", &proof, &BODY).unwrap()
    }

    fn operator_claim(row: &AccountRow, token: &IssuedToken, nonce: u8) -> OperatorClaim {
        claim(
            row.id,
            OperatorTokenKind::Operator,
            token.secret.expose(),
            nonce,
        )
    }

    #[test]
    fn every_signed_operation_names_its_nodes() {
        let named: Vec<&str> = SIGNED_NODES
            .iter()
            .map(|(operation, _)| *operation)
            .collect();

        assert_eq!(named, sdk::SIGNED_RPCS);
        for operation in sdk::SIGNED_RPCS {
            assert!(!signed_nodes(operation).is_empty(), "{operation}");
            for node in signed_nodes(operation) {
                assert!(PermissionNode::parse(node).is_ok(), "{node}");
            }
        }
        assert!(signed_nodes("plugin.kv.call").is_empty());
        assert!(signed_nodes("account.get").is_empty());
    }

    #[test]
    fn the_signature_kind_codes_are_the_stored_token_kinds() {
        assert_eq!(OperatorTokenKind::Combo.code(), TokenKind::Combo as u32);
        assert_eq!(
            OperatorTokenKind::Operator.code(),
            TokenKind::Operator as u32
        );
    }

    #[test]
    fn an_operator_node_is_any_node_a_signed_operation_accepts() {
        let set = |text: &str| PermissionSet::parse(text).unwrap();

        assert!(holds_an_operator_node(&set(
            "admin.account.permissions.set"
        )));
        assert!(holds_an_operator_node(&set("admin.*")));
        assert!(holds_an_operator_node(&set("*")));
        assert!(!holds_an_operator_node(&set("command.*")));
        assert!(!holds_an_operator_node(&set("admin.audit.read")));
        assert!(!holds_an_operator_node(&PermissionSet::empty()));
    }

    #[tokio::test]
    async fn operator_login_issues_an_operator_token_and_logout_ends_it() {
        let accounts = accounts(&InProcessBus::new()).await;
        let (row, token) = login(&accounts).await;

        assert_eq!(
            token.expires_at,
            NOW.saturating_add(Duration::from_secs(43_200))
        );
        let hash = token.secret.hash();
        let stored = accounts.store.token(TokenKind::Operator, hash.as_str());
        assert_eq!(stored.await.unwrap().unwrap().account_id, row.id);
        accounts
            .verify_operator(&operator_claim(&row, &token, 1), NOW)
            .await
            .unwrap();

        accounts.end_operator(&token.secret).await.unwrap();
        let after = accounts
            .verify_operator(&operator_claim(&row, &token, 2), NOW)
            .await;
        assert!(matches!(after, Err(OperatorRefusal::BadSignature(_))));
    }

    #[tokio::test]
    async fn operator_login_refuses_an_account_without_operator_nodes() {
        let accounts = accounts(&InProcessBus::new()).await;

        let refused = accounts
            .login_operator("bob", "correct horse", CLIENT, NOW)
            .await;
        assert!(matches!(refused, Err(AccountError::WrongPassword)));
        let wrong = accounts
            .login_operator("alice", "wrong horse!", CLIENT, NOW)
            .await;
        assert!(matches!(wrong, Err(AccountError::WrongPassword)));
    }

    #[tokio::test]
    async fn a_signature_inside_the_skew_is_accepted_and_one_past_it_refused() {
        let accounts = accounts(&InProcessBus::new()).await;
        let (row, token) = login(&accounts).await;
        let skew = Duration::from_secs(60);

        let late = NOW.saturating_add(skew);
        accounts
            .verify_operator(&operator_claim(&row, &token, 1), late)
            .await
            .unwrap();
        let past = late.saturating_add(Duration::from_millis(1));
        let refused = accounts
            .verify_operator(&operator_claim(&row, &token, 2), past)
            .await;
        assert!(matches!(refused, Err(OperatorRefusal::Skew)));
    }

    #[tokio::test]
    async fn a_replayed_nonce_is_refused_by_every_sdk_on_the_bucket() {
        let bus = InProcessBus::new();
        let first = accounts(&bus).await;
        let (row, token) = login(&first).await;
        let second = first.clone().with_operator_nonces(nonces(&bus).await);
        let claim = operator_claim(&row, &token, 1);

        first.verify_operator(&claim, NOW).await.unwrap();
        let again = first.verify_operator(&claim, NOW).await;
        assert!(matches!(again, Err(OperatorRefusal::Replayed)));
        let elsewhere = second.verify_operator(&claim, NOW).await;
        assert!(matches!(elsewhere, Err(OperatorRefusal::Replayed)));
    }

    #[tokio::test]
    async fn without_the_nonce_bucket_a_signature_is_refused() {
        let accounts = accounts(&InProcessBus::new()).await;
        let (row, token) = login(&accounts).await;
        let mut unshared = accounts.clone();
        unshared.nonces = None;

        let refused = unshared
            .verify_operator(&operator_claim(&row, &token, 1), NOW)
            .await;
        assert!(matches!(refused, Err(OperatorRefusal::Unavailable)));
    }

    #[tokio::test]
    async fn an_expired_token_or_a_game_session_signs_nothing() {
        let accounts = accounts(&InProcessBus::new()).await;
        let (row, token) = login(&accounts).await;

        let expired = NOW.saturating_add(Duration::from_secs(43_200));
        let kind = OperatorTokenKind::Operator;
        let stale = claim_at(row.id, kind, token.secret.expose(), 1, expired);
        let refused = accounts.verify_operator(&stale, expired).await;
        assert!(matches!(refused, Err(OperatorRefusal::BadSignature(_))));

        let session = accounts.issue(row.id, TokenKind::Session, Duration::from_secs(60), NOW);
        let session = session.await.unwrap();
        let as_combo = claim(row.id, OperatorTokenKind::Combo, session.secret.expose(), 2);
        let refused = accounts.verify_operator(&as_combo, NOW).await;
        assert!(matches!(refused, Err(OperatorRefusal::BadSignature(_))));
    }

    #[tokio::test]
    async fn a_combo_token_signs_for_its_account() {
        let accounts = accounts(&InProcessBus::new()).await;
        let (row, _) = login(&accounts).await;
        let combo = accounts.issue(row.id, TokenKind::Combo, Duration::from_secs(60), NOW);
        let combo = combo.await.unwrap();

        let claim = claim(row.id, OperatorTokenKind::Combo, combo.secret.expose(), 1);
        let signer = accounts.verify_operator(&claim, NOW).await.unwrap();
        assert_eq!(signer.username, "alice");
    }

    #[tokio::test]
    async fn a_banned_or_deleted_signer_is_refused() {
        let accounts = accounts(&InProcessBus::new()).await;
        let (row, token) = login(&accounts).await;

        accounts
            .ban(row.id, BanUntil::Permanent, "", NOW)
            .await
            .unwrap();
        let banned = accounts
            .verify_operator(&operator_claim(&row, &token, 1), NOW)
            .await;
        assert!(matches!(
            banned,
            Err(OperatorRefusal::Account(AccountError::Banned { .. }))
        ));

        accounts.unban(row.id, NOW).await.unwrap();
        accounts.delete(row.id, NOW).await.unwrap();
        let deleted = accounts
            .verify_operator(&operator_claim(&row, &token, 2), NOW)
            .await;
        assert!(matches!(deleted, Err(OperatorRefusal::BadSignature(_))));
    }

    #[tokio::test]
    async fn a_password_change_ends_operator_tokens() {
        let accounts = accounts(&InProcessBus::new()).await;
        let (row, token) = login(&accounts).await;

        let changed = accounts.change_password(&row, Some("correct horse"), "battery staple", NOW);
        changed.await.unwrap();
        let refused = accounts
            .verify_operator(&operator_claim(&row, &token, 1), NOW)
            .await;
        assert!(matches!(refused, Err(OperatorRefusal::BadSignature(_))));
    }
}
