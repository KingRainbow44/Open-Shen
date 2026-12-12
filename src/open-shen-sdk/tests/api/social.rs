use open_shen_data::IdentityRow;
use open_shen_sdk::api::auth::API_KEY_HEADER;
use open_shen_types::{AccountId, UnixMillis};
use reqwest::{RequestBuilder, StatusCode};
use serde_json::{Value, json};

use crate::harness::{FILE_KEY, Harness, answer, error_code, harness};

fn sign_in(harness: &Harness, body: Value) -> RequestBuilder {
    harness
        .post("/social/sign-in")
        .header(API_KEY_HEADER, FILE_KEY)
        .json(&body)
}

fn link(harness: &Harness, session: &str, provider: &str, subject: &str) -> RequestBuilder {
    harness
        .post("/social/link")
        .header(API_KEY_HEADER, FILE_KEY)
        .bearer_auth(session)
        .json(&json!({ "provider": provider, "subject": subject }))
}

fn unlink(harness: &Harness, session: &str, provider: &str, subject: &str) -> RequestBuilder {
    let path = format!("/account/identities/{provider}/{subject}");
    harness
        .client
        .delete(harness.url(&path))
        .bearer_auth(session)
}

fn account_id(body: &Value) -> AccountId {
    AccountId(body["account"]["id"].as_u64().unwrap().try_into().unwrap())
}

async fn link_at(harness: &Harness, account: AccountId, provider: &str, at: u64) {
    let row = IdentityRow {
        provider: provider.into(),
        subject: "7".into(),
        account_id: account,
        created_at: UnixMillis(at),
    };
    harness.store.link_identity(&row).await.unwrap();
}

/// A passwordless account with one identity and a web session.
async fn social_account(harness: &Harness, provider: &str, subject: &str) -> (AccountId, String) {
    let body = json!({ "provider": provider, "subject": subject });
    let (status, body) = answer(sign_in(harness, body)).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let token = body["session"]["token"].as_str().unwrap().to_owned();
    (account_id(&body), token)
}

#[tokio::test]
async fn a_new_pair_creates_one_passwordless_account_and_signs_it_in_again() {
    let harness = harness().await;
    let pair = json!({ "provider": "discord", "subject": "80351110224678912" });

    let (status, first) = answer(sign_in(&harness, pair.clone())).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["created"], true);
    assert_eq!(first["account"]["has_password"], false);
    assert_eq!(first["account"]["email"], Value::Null);
    let username = first["account"]["username"].as_str().unwrap();
    let suffix = username.strip_prefix("discord-").unwrap();
    assert_eq!(suffix.len(), 10, "{username}");
    assert!(
        suffix
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    );

    let id = account_id(&first);
    let token = first["session"]["token"].as_str().unwrap();
    let opened = harness
        .accounts
        .web_session(token, UnixMillis::now())
        .await
        .unwrap();
    assert_eq!(opened.id, id);
    assert!(opened.password_hash.is_empty());

    let (status, second) = answer(sign_in(&harness, pair)).await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(second["created"], false);
    assert_eq!(account_id(&second), id);
    assert_ne!(second["session"]["token"], first["session"]["token"]);
}

#[tokio::test]
async fn a_long_provider_leaves_the_random_part_of_the_username_whole() {
    let harness = harness().await;
    let provider = "p".repeat(64);
    let (status, body) = answer(sign_in(
        &harness,
        json!({ "provider": provider, "subject": "1" }),
    ))
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let username = body["account"]["username"].as_str().unwrap();
    assert_eq!(username.len(), 64, "{username}");
    assert_eq!(username.rsplit_once('-').unwrap().1.len(), 10);
}

#[tokio::test]
async fn concurrent_first_sign_ins_of_one_pair_end_with_one_live_account() {
    let harness = harness().await;
    let pair = json!({ "provider": "github", "subject": "583231" });

    let tasks: Vec<_> = (0..8)
        .map(|_| tokio::spawn(answer(sign_in(&harness, pair.clone()))))
        .collect();
    let mut answers = Vec::new();
    for task in tasks {
        answers.push(task.await.unwrap());
    }

    let mut created = 0;
    let winner = account_id(&answers[0].1);
    for (status, body) in &answers {
        assert_eq!(*status, StatusCode::OK, "{body}");
        assert_eq!(account_id(body), winner);
        created += usize::from(body["created"] == true);
    }
    assert_eq!(created, 1);

    let mut id = 1;
    while let Some(row) = harness.store.account_by_id(AccountId(id)).await.unwrap() {
        if row.id != winner {
            assert!(row.deleted_at.is_some(), "account {id} is a live loser");
            assert!(row.purge_after.is_some());
        }
        id += 1;
    }
}

#[tokio::test]
async fn a_pair_whose_account_is_gone_signs_in_to_a_new_one() {
    let harness = harness().await;
    link_at(&harness, AccountId(999), "github", 1).await;

    let pair = json!({ "provider": "github", "subject": "7" });
    let (status, body) = answer(sign_in(&harness, pair)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["created"], true);
    let linked = harness
        .store
        .identity("github", "7")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(linked.account_id, account_id(&body));
}

#[tokio::test]
async fn a_deleted_account_signs_in_only_with_reactivate() {
    let harness = harness().await;
    let (id, _) = social_account(&harness, "discord", "1").await;
    let deleted = harness
        .accounts
        .delete(id, UnixMillis::now())
        .await
        .unwrap();

    let pair = json!({ "provider": "discord", "subject": "1" });
    let (status, body) = answer(sign_in(&harness, pair)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let details = error_code(&body, "account_deleted");
    assert_eq!(details["purge_after_ms"], deleted.purge_after.unwrap().0);

    let pair = json!({ "provider": "discord", "subject": "1", "reactivate": true });
    let (status, body) = answer(sign_in(&harness, pair)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["created"], false);
    assert_eq!(account_id(&body), id);
    assert_eq!(body["account"]["deletion"], Value::Null);
}

#[tokio::test]
async fn a_bad_provider_or_subject_is_an_invalid_identity() {
    let harness = harness().await;
    let long_subject = "s".repeat(256);
    let long_provider = "p".repeat(65);
    let refused = [
        ("Discord", "1"),
        ("", "1"),
        (long_provider.as_str(), "1"),
        ("dis cord", "1"),
        ("discord", ""),
        ("discord", long_subject.as_str()),
        ("discord", "a\nb"),
    ];

    for (provider, subject) in refused {
        let pair = json!({ "provider": provider, "subject": subject });
        let (status, body) = answer(sign_in(&harness, pair)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{provider:?} {subject:?}");
        let details = error_code(&body, "invalid_identity");
        assert!(details["reason"].is_string());
    }

    let longest = json!({ "provider": "discord", "subject": "s".repeat(255) });
    let (status, _) = answer(sign_in(&harness, longest)).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn a_sign_in_body_with_a_missing_or_unknown_field_is_a_bad_request() {
    let harness = harness().await;
    let bodies = [
        json!({ "provider": "discord" }),
        json!({ "provider": "discord", "subject": "1", "email": "a@b.c" }),
    ];

    for body in bodies {
        let (status, answered) = answer(sign_in(&harness, body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        error_code(&answered, "bad_request");
    }
}

#[tokio::test]
async fn sign_in_and_link_need_the_api_key() {
    let harness = harness().await;
    let account = harness.account("lumine", None).await;
    let session = harness.session(account.id).await;
    let pair = json!({ "provider": "discord", "subject": "1" });

    let (status, body) = answer(harness.post("/social/sign-in").json(&pair)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    error_code(&body, "invalid_api_key");

    let request = harness
        .post("/social/link")
        .bearer_auth(&session)
        .json(&pair);
    let (status, body) = answer(request).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    error_code(&body, "invalid_api_key");
}

#[tokio::test]
async fn a_linked_pair_signs_its_account_in_and_another_account_cannot_take_it() {
    let harness = harness().await;
    let lumine = harness.account("lumine", None).await;
    let session = harness.session(lumine.id).await;

    let (status, linked) = answer(link(&harness, &session, "github", "42")).await;
    assert_eq!(status, StatusCode::CREATED, "{linked}");
    assert_eq!(linked["provider"], "github");
    assert_eq!(linked["subject"], "42");
    assert!(linked["linked_at_ms"].as_u64().unwrap() > 0);

    let (status, again) = answer(link(&harness, &session, "github", "42")).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(again, linked);

    let pair = json!({ "provider": "github", "subject": "42" });
    let (status, body) = answer(sign_in(&harness, pair)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["created"], false);
    assert_eq!(account_id(&body), lumine.id);
    assert_eq!(body["account"]["has_password"], true);

    let aether = harness.account("aether", None).await;
    let other = harness.session(aether.id).await;
    let (status, body) = answer(link(&harness, &other, "github", "42")).await;
    assert_eq!(status, StatusCode::CONFLICT);
    error_code(&body, "identity_taken");

    let (status, body) = answer(link(&harness, &other, "GitHub", "42")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    error_code(&body, "invalid_identity");
}

#[tokio::test]
async fn the_identity_list_is_oldest_first() {
    let harness = harness().await;
    let account = harness.account("lumine", None).await;
    let session = harness.session(account.id).await;
    link_at(&harness, account.id, "alpha", 2_000).await;
    link_at(&harness, account.id, "zeta", 1_000).await;

    let (status, body) = answer(harness.get("/account/identities").bearer_auth(&session)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({ "identities": [
            { "provider": "zeta", "subject": "7", "linked_at_ms": 1_000 },
            { "provider": "alpha", "subject": "7", "linked_at_ms": 2_000 },
        ] })
    );

    let (status, body) = answer(harness.get("/account/identities")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    error_code(&body, "invalid_session");
}

#[tokio::test]
async fn the_last_identity_of_a_passwordless_account_stays_until_a_password_is_set() {
    let harness = harness().await;
    let (id, session) = social_account(&harness, "discord", "1").await;

    let (status, body) = answer(unlink(&harness, &session, "discord", "1")).await;
    assert_eq!(status, StatusCode::CONFLICT);
    error_code(&body, "last_sign_in_method");
    assert!(
        harness
            .store
            .identity("discord", "1")
            .await
            .unwrap()
            .is_some()
    );

    harness
        .store
        .set_account_password(id, "$argon2id$stand-in", UnixMillis::now())
        .await
        .unwrap();
    let (status, body) = answer(unlink(&harness, &session, "discord", "1")).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    assert!(
        harness
            .store
            .identity("discord", "1")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn a_passwordless_account_with_two_identities_unlinks_one() {
    let harness = harness().await;
    let (id, session) = social_account(&harness, "discord", "1").await;
    let (status, _) = answer(link(&harness, &session, "github", "2")).await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, _) = answer(unlink(&harness, &session, "discord", "1")).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = answer(unlink(&harness, &session, "github", "2")).await;
    assert_eq!(status, StatusCode::CONFLICT);
    error_code(&body, "last_sign_in_method");
    assert_eq!(harness.store.identities(id).await.unwrap().len(), 1);
}

#[tokio::test]
async fn unlinking_a_pair_the_account_does_not_hold_is_identity_not_found() {
    let harness = harness().await;
    let (_, owner) = social_account(&harness, "discord", "1").await;
    let account = harness.account("lumine", None).await;
    let session = harness.session(account.id).await;

    for (provider, subject) in [("discord", "1"), ("discord", "2"), ("x", "%FF")] {
        let (status, body) = answer(unlink(&harness, &session, provider, subject)).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{provider} {subject}");
        error_code(&body, "identity_not_found");
    }

    let (status, _) = answer(harness.get("/account/identities").bearer_auth(&owner)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        harness
            .store
            .identity("discord", "1")
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn a_percent_encoded_subject_unlinks() {
    let harness = harness().await;
    let account = harness.account("lumine", None).await;
    let session = harness.session(account.id).await;
    let (status, _) = answer(link(&harness, &session, "oidc", "a/b")).await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, body) = answer(unlink(&harness, &session, "oidc", "a%2Fb")).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    assert!(
        harness
            .store
            .identities(account.id)
            .await
            .unwrap()
            .is_empty()
    );
}
