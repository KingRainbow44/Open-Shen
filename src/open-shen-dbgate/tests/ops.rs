use std::num::NonZeroU64;
use std::time::Duration;

use open_shen_data::{
    BlobKind, BlockWrite, DataVersion, DatabaseConfig, DeadOfflineOpRow, GachaRecordWrite,
    OfflineOpRequestId, OfflineOpRow, OfflineOpSeq, PlayerSummary, PlayerWrite, SealedBlob, Store,
};
use open_shen_dbgate::ops::{
    self, AppendOutcome, FindBy, ImportBlocks, ImportRequest, NewOfflineOp, SaveResult, Trim,
    UidOutcome,
};
use open_shen_types::{AccountId, BlockId, ItemId, Retcode, Uid, UnixMillis};

const FIRST: Uid = Uid(100_000_000);
const PAGE: u32 = 16;
const NOW: UnixMillis = UnixMillis(1_000_000);

async fn store() -> Store {
    let config = DatabaseConfig {
        url: "sqlite::memory:".into(),
        ..DatabaseConfig::default()
    };
    Store::connect(&config).await.unwrap()
}

async fn uid_for(store: &Store, account: u32) -> Uid {
    let outcome = ops::player_uid(store, AccountId(account), FIRST, NOW).await;
    let UidOutcome::Ready { uid, .. } = outcome.unwrap() else {
        panic!("account {account} was refused a uid");
    };
    uid
}

fn player(uid: Uid, version: u32, nickname: &str) -> PlayerWrite {
    PlayerWrite {
        uid,
        data_version: DataVersion(version),
        summary: PlayerSummary {
            nickname: nickname.into(),
            level: 3,
        },
        blob: SealedBlob::seal(BlobKind::Player, nickname.as_bytes()).unwrap(),
        finished_res_collections: Vec::new(),
    }
}

fn block(id: u32, version: u32) -> BlockWrite {
    BlockWrite {
        block_id: BlockId(id),
        data_version: DataVersion(version),
        blob: SealedBlob::seal(BlobKind::Block, &id.to_le_bytes()).unwrap(),
    }
}

fn corrupt() -> SealedBlob {
    SealedBlob::from_stored(b"not a sealed frame".to_vec())
}

fn op(uid: Uid, request: u64) -> NewOfflineOp {
    NewOfflineOp {
        uid,
        request_id: NonZeroU64::new(request).map(OfflineOpRequestId),
        kind: 2,
        payload: b"grant".to_vec(),
    }
}

fn parked(uid: Uid, seq: u64, reason: &str) -> DeadOfflineOpRow {
    DeadOfflineOpRow {
        uid,
        op: OfflineOpRow {
            seq: OfflineOpSeq(seq),
            kind: 2,
            payload: b"grant".to_vec(),
            created_at: UnixMillis(10),
        },
        reason: reason.into(),
        replay_request: NonZeroU64::new(seq + 1000).unwrap(),
        parked_at: NOW,
    }
}

fn wishes(store: &Store, uid: Uid, items: &[u32], at: u64) -> impl Future<Output = ()> {
    let records: Vec<_> = items
        .iter()
        .map(|&item| GachaRecordWrite {
            gacha_type: 301,
            schedule_id: 9,
            item_id: ItemId(item),
            at: UnixMillis(at),
        })
        .collect();
    async move { store.append_gacha_records(uid, &records).await.unwrap() }
}

fn seqs(rows: &[OfflineOpRow]) -> Vec<u64> {
    rows.iter().map(|row| row.seq.0).collect()
}

async fn append(store: &Store, op: NewOfflineOp) -> AppendOutcome {
    ops::append(store, op, NOW).await.unwrap()
}

#[tokio::test]
async fn the_uid_lookup_carries_the_finished_res_collections_of_the_last_save() {
    let store = store().await;
    let uid = uid_for(&store, 1).await;
    let saved = PlayerWrite {
        finished_res_collections: vec![1001, 1002],
        ..player(uid, 1, "Aether")
    };
    ops::save_player(&store, saved, NOW).await.unwrap();

    let outcome = ops::player_uid(&store, AccountId(1), FIRST, NOW)
        .await
        .unwrap();
    assert_eq!(
        outcome,
        UidOutcome::Ready {
            uid,
            created: false,
            finished_res_collections: vec![1001, 1002],
        }
    );
}

#[tokio::test]
async fn the_first_uid_request_creates_and_the_second_returns_the_same_uid() {
    let store = store().await;
    let first = ops::player_uid(&store, AccountId(1), FIRST, NOW)
        .await
        .unwrap();
    let second = ops::player_uid(&store, AccountId(1), FIRST, NOW)
        .await
        .unwrap();
    assert_eq!(
        first,
        UidOutcome::Ready {
            uid: FIRST,
            created: true,
            finished_res_collections: Vec::new(),
        }
    );
    assert_eq!(
        second,
        UidOutcome::Ready {
            uid: FIRST,
            created: false,
            finished_res_collections: Vec::new(),
        }
    );
    assert_eq!(first.retcode(), Retcode::SUCC);
    assert_eq!(uid_for(&store, 2).await, Uid(FIRST.0 + 1));
}

#[tokio::test]
async fn loading_an_unknown_uid_reports_a_new_player() {
    let store = store().await;
    let loaded = ops::load_player(&store, FIRST, PAGE).await.unwrap();
    assert_eq!(loaded.record, None);
    assert!(loaded.blocks.blocks.is_empty());
    assert_eq!(loaded.blocks.next, None);
    assert_eq!(loaded.created_at, None);
}

#[tokio::test]
async fn a_new_player_load_carries_the_uid_creation_time() {
    let store = store().await;
    let uid = uid_for(&store, 1).await;
    let loaded = ops::load_player(&store, uid, PAGE).await.unwrap();
    assert_eq!(loaded.record, None);
    assert_eq!(loaded.created_at, Some(NOW));
}

#[tokio::test]
async fn a_saved_player_loads_back_with_its_version_and_first_block_page() {
    let store = store().await;
    let uid = uid_for(&store, 1).await;
    let saved = ops::save_player(&store, player(uid, 4, "Lumine"), NOW).await;
    assert_eq!(saved.unwrap(), SaveResult::Written);
    let blocks: Vec<_> = (1..=20).map(|id| block(id, 1)).collect();
    ops::save_blocks(&store, uid, blocks, NOW).await.unwrap();

    let loaded = ops::load_player(&store, uid, PAGE).await.unwrap();
    let record = loaded.record.unwrap();
    assert_eq!(record.data_version, DataVersion(4));
    assert_eq!(record.summary.nickname, "Lumine");
    assert_eq!(record.blob.open(BlobKind::Player).unwrap(), b"Lumine");
    assert_eq!(loaded.blocks.blocks.len(), 16);
    assert_eq!(loaded.blocks.next, Some(BlockId(16)));
}

#[tokio::test]
async fn block_pages_walk_every_block_once_in_ascending_order() {
    let store = store().await;
    let uid = uid_for(&store, 1).await;
    let ids = [40, 3, 17, 8, 25, 1, 33];
    let blocks: Vec<_> = ids.iter().map(|&id| block(id, 1)).collect();
    ops::save_blocks(&store, uid, blocks, NOW).await.unwrap();

    let mut seen = Vec::new();
    let mut after = BlockId(0);
    loop {
        let page = ops::load_blocks(&store, uid, after, 3).await.unwrap();
        seen.extend(page.blocks.iter().map(|block| block.block_id.0));
        let Some(next) = page.next else { break };
        after = next;
    }
    assert_eq!(seen, [1, 3, 8, 17, 25, 33, 40]);
}

#[tokio::test]
async fn a_save_below_the_stored_version_is_stale_and_names_the_stored_version() {
    let store = store().await;
    ops::save_player(&store, player(FIRST, 7, "a"), NOW)
        .await
        .unwrap();
    let stale = ops::save_player(&store, player(FIRST, 6, "b"), NOW).await;
    assert_eq!(
        stale.unwrap(),
        SaveResult::Stale {
            stored: DataVersion(7)
        }
    );
}

#[tokio::test]
async fn a_retried_save_with_the_same_version_is_written_again() {
    let store = store().await;
    for _ in 0..2 {
        let saved = ops::save_player(&store, player(FIRST, 7, "a"), NOW).await;
        assert_eq!(saved.unwrap(), SaveResult::Written);
    }
}

#[tokio::test]
async fn a_corrupt_blob_is_rejected_and_the_row_is_unchanged() {
    let store = store().await;
    ops::save_player(&store, player(FIRST, 1, "kept"), NOW)
        .await
        .unwrap();
    let bad = PlayerWrite {
        blob: corrupt(),
        ..player(FIRST, 2, "lost")
    };
    assert_eq!(
        ops::save_player(&store, bad, NOW).await.unwrap(),
        SaveResult::Rejected
    );
    let stored = store.load_player(FIRST).await.unwrap().unwrap();
    assert_eq!(
        (stored.data_version, stored.summary.nickname.as_str()),
        (DataVersion(1), "kept")
    );
}

#[tokio::test]
async fn one_rejected_block_does_not_stop_the_other_blocks() {
    let store = store().await;
    let bad = BlockWrite {
        blob: corrupt(),
        ..block(2, 1)
    };
    let results = ops::save_blocks(&store, FIRST, vec![block(1, 1), bad, block(3, 1)], NOW)
        .await
        .unwrap();
    assert_eq!(
        results,
        [
            (BlockId(1), SaveResult::Written),
            (BlockId(2), SaveResult::Rejected),
            (BlockId(3), SaveResult::Written),
        ]
    );
    let stored: Vec<_> = store.load_blocks(FIRST).await.unwrap();
    let ids: Vec<_> = stored.iter().map(|block| block.block_id.0).collect();
    assert_eq!(ids, [1, 3]);
}

#[tokio::test]
async fn a_retried_append_returns_the_original_seq_as_duplicate() {
    let store = store().await;
    let uid = uid_for(&store, 1).await;
    assert_eq!(
        append(&store, op(uid, 55)).await,
        AppendOutcome::Appended(OfflineOpSeq(1))
    );
    assert_eq!(
        append(&store, op(uid, 55)).await,
        AppendOutcome::Duplicate(OfflineOpSeq(1))
    );
}

#[tokio::test]
async fn the_game_can_append_with_a_request_id() {
    let store = store().await;
    let uid = uid_for(&store, 1).await;
    append(&store, op(uid, 0)).await;
    assert_eq!(
        append(&store, op(uid, u64::MAX)).await,
        AppendOutcome::Appended(OfflineOpSeq(2))
    );
}

#[tokio::test]
async fn two_appends_without_a_request_id_both_queue() {
    let store = store().await;
    let uid = uid_for(&store, 1).await;
    assert_eq!(
        append(&store, op(uid, 0)).await,
        AppendOutcome::Appended(OfflineOpSeq(1))
    );
    assert_eq!(
        append(&store, op(uid, 0)).await,
        AppendOutcome::Appended(OfflineOpSeq(2))
    );
}

#[tokio::test]
async fn an_append_for_a_uid_without_a_player_row_is_no_such_player() {
    let store = store().await;
    assert_eq!(
        append(&store, op(FIRST, 1)).await,
        AppendOutcome::NoSuchPlayer
    );
}

#[tokio::test]
async fn a_full_queue_answers_queue_full() {
    let store = store().await;
    let uid = uid_for(&store, 1).await;
    for _ in 0..1000 {
        append(&store, op(uid, 0)).await;
    }
    assert_eq!(append(&store, op(uid, 0)).await, AppendOutcome::QueueFull);
}

#[tokio::test]
async fn list_returns_ops_after_the_cursor_and_reports_more() {
    let store = store().await;
    let uid = uid_for(&store, 1).await;
    for _ in 0..5 {
        append(&store, op(uid, 0)).await;
    }
    let (first, more) = ops::list_offline_ops(&store, uid, OfflineOpSeq(1), 2)
        .await
        .unwrap();
    assert_eq!((seqs(&first), more), (vec![2, 3], true));
    let (rest, more) = ops::list_offline_ops(&store, uid, OfflineOpSeq(3), 2)
        .await
        .unwrap();
    assert_eq!((seqs(&rest), more), (vec![4, 5], true));
    let (none, more) = ops::list_offline_ops(&store, uid, OfflineOpSeq(5), 2)
        .await
        .unwrap();
    assert_eq!((none.len(), more), (0, false));
    let (clamped, _) = ops::list_offline_ops(&store, uid, OfflineOpSeq(0), 0)
        .await
        .unwrap();
    assert_eq!(seqs(&clamped), [1]);
}

#[tokio::test]
async fn find_by_nickname_never_returns_blobs() {
    let store = store().await;
    ops::save_player(&store, player(FIRST, 2, "Aether"), NOW)
        .await
        .unwrap();
    let by_name = ops::find(&store, FindBy::Nickname("Aether".into()), 20)
        .await
        .unwrap();
    assert_eq!(by_name.len(), 1);
    assert_eq!((by_name[0].uid, by_name[0].sealed_bytes), (FIRST, 0));
    let by_uid = ops::find(&store, FindBy::Uid(FIRST), 20).await.unwrap();
    let sealed = SealedBlob::seal(BlobKind::Player, b"Aether").unwrap();
    assert_eq!(by_uid[0].sealed_bytes, sealed.as_bytes().len());
    assert_eq!(by_uid[0].data_version, DataVersion(2));
}

#[tokio::test]
async fn find_by_account_reads_its_uid_player() {
    let store = store().await;
    let uid = uid_for(&store, 8).await;
    ops::save_player(&store, player(uid, 1, "Kaeya"), NOW)
        .await
        .unwrap();
    let found = ops::find(&store, FindBy::Account(AccountId(8)), 20)
        .await
        .unwrap();
    assert_eq!(found[0].nickname, "Kaeya");
    let none = ops::find(&store, FindBy::Account(AccountId(9)), 20)
        .await
        .unwrap();
    assert!(none.is_empty());
}

fn import(expected: u32, block_ids: &[u32]) -> ImportRequest {
    ImportRequest {
        uid: FIRST,
        expected: DataVersion(expected),
        summary: PlayerSummary {
            nickname: "imported".into(),
            level: 9,
        },
        blob: SealedBlob::seal(BlobKind::Player, b"imported").unwrap(),
        block_ids: block_ids.iter().copied().map(BlockId).collect(),
    }
}

fn import_page(expected: u32, blocks: Vec<(BlockId, SealedBlob)>) -> ImportBlocks {
    ImportBlocks {
        uid: FIRST,
        expected: DataVersion(expected),
        blocks,
        check_only: false,
    }
}

fn check_page(expected: u32, blocks: Vec<(BlockId, SealedBlob)>) -> ImportBlocks {
    ImportBlocks {
        check_only: true,
        ..import_page(expected, blocks)
    }
}

fn imported_block(id: u32) -> (BlockId, SealedBlob) {
    let blob = SealedBlob::seal(BlobKind::Block, format!("imported {id}").as_bytes());
    (BlockId(id), blob.unwrap())
}

/// The stored player at version 5 with blocks 1 and 2 at version 3.
async fn live_player(store: &Store) {
    ops::save_player(store, player(FIRST, 5, "live"), NOW)
        .await
        .unwrap();
    let blocks = vec![block(1, 3), block(2, 3)];
    ops::save_blocks(store, FIRST, blocks, NOW).await.unwrap();
}

async fn stored_blocks(store: &Store) -> Vec<(u32, u32, Vec<u8>)> {
    let blocks = store.load_blocks(FIRST).await.unwrap().into_iter();
    blocks
        .map(|block| {
            let opened = block.blob.open(BlobKind::Block).unwrap();
            (block.block_id.0, block.data_version.0, opened)
        })
        .collect()
}

async fn stored_record(store: &Store) -> (DataVersion, String) {
    let record = store.load_player(FIRST).await.unwrap().unwrap();
    (record.data_version, record.summary.nickname)
}

#[tokio::test]
async fn a_refused_import_step_writes_nothing() {
    let store = store().await;
    live_player(&store).await;
    let before = stored_blocks(&store).await;
    let corrupt_record = ImportRequest {
        blob: corrupt(),
        ..import(5, &[2])
    };
    let corrupt_page = vec![imported_block(2), (BlockId(3), corrupt())];

    let begin_stale = ops::begin_import(&store, &import(4, &[2])).await;
    let begin_bad = ops::begin_import(&store, &corrupt_record).await;
    let page_stale = ops::import_blocks(&store, import_page(4, vec![imported_block(2)]), NOW).await;
    let page_bad = ops::import_blocks(&store, import_page(5, corrupt_page), NOW).await;
    let commit_stale = ops::commit_import(&store, import(4, &[2]), NOW).await;
    let commit_bad = ops::commit_import(&store, corrupt_record, NOW).await;

    let stale = SaveResult::Stale {
        stored: DataVersion(5),
    };
    assert_eq!(begin_stale.unwrap(), stale);
    assert_eq!(begin_bad.unwrap(), SaveResult::Rejected);
    assert_eq!(page_stale.unwrap(), stale);
    assert_eq!(page_bad.unwrap(), SaveResult::Rejected);
    assert_eq!(commit_stale.unwrap(), stale);
    assert_eq!(commit_bad.unwrap(), SaveResult::Rejected);
    assert_eq!(stored_record(&store).await, (DataVersion(5), "live".into()));
    assert_eq!(stored_blocks(&store).await, before);
}

#[tokio::test]
async fn an_import_begin_writes_nothing_and_lets_a_current_version_go_on() {
    let store = store().await;
    live_player(&store).await;
    let before = stored_blocks(&store).await;

    let begun = ops::begin_import(&store, &import(5, &[2, 3])).await;

    assert_eq!(begun.unwrap(), SaveResult::Written);
    assert_eq!(stored_record(&store).await, (DataVersion(5), "live".into()));
    assert_eq!(stored_blocks(&store).await, before);
}

#[tokio::test]
async fn a_staged_import_writes_pages_one_version_up_then_drops_old_blocks_and_writes_the_row() {
    let store = store().await;
    live_player(&store).await;

    let begun = ops::begin_import(&store, &import(5, &[2, 3])).await;
    let first = ops::import_blocks(&store, import_page(5, vec![imported_block(2)]), NOW).await;
    let second = ops::import_blocks(&store, import_page(5, vec![imported_block(3)]), NOW).await;
    let paged = stored_blocks(&store).await;
    let committed = ops::commit_import(&store, import(5, &[2, 3]), NOW).await;

    assert_eq!(begun.unwrap(), SaveResult::Written);
    assert_eq!(first.unwrap(), SaveResult::Written);
    assert_eq!(second.unwrap(), SaveResult::Written);
    assert_eq!(paged.len(), 3, "block 1 stays until the commit");
    assert_eq!(committed.unwrap(), SaveResult::Written);
    let record = store.load_player(FIRST).await.unwrap().unwrap();
    assert_eq!(record.data_version, DataVersion(6));
    assert_eq!(record.blob.open(BlobKind::Player).unwrap(), b"imported");
    let expected = vec![
        (2, 4, b"imported 2".to_vec()),
        (3, 1, b"imported 3".to_vec()),
    ];
    assert_eq!(stored_blocks(&store).await, expected);
}

#[tokio::test]
async fn a_check_only_page_verifies_every_blob_and_writes_nothing() {
    let store = store().await;
    live_player(&store).await;
    let before = stored_blocks(&store).await;
    let corrupt_page = vec![imported_block(2), (BlockId(3), corrupt())];

    let bad = ops::import_blocks(&store, check_page(5, corrupt_page), NOW).await;
    let good = ops::import_blocks(&store, check_page(5, vec![imported_block(2)]), NOW).await;

    assert_eq!(bad.unwrap(), SaveResult::Rejected);
    assert_eq!(good.unwrap(), SaveResult::Written);
    assert_eq!(stored_blocks(&store).await, before);
}

#[tokio::test]
async fn a_rerun_after_a_partial_import_finishes_it() {
    let store = store().await;
    live_player(&store).await;
    let pages = || {
        [
            import_page(5, vec![imported_block(2)]),
            import_page(5, vec![imported_block(3)]),
        ]
    };
    let [first, _] = pages();
    ops::import_blocks(&store, first, NOW).await.unwrap();

    let begun = ops::begin_import(&store, &import(5, &[2, 3])).await;
    for page in pages() {
        let check = ImportBlocks {
            check_only: true,
            ..page.clone()
        };
        let checked = ops::import_blocks(&store, check, NOW).await;
        assert_eq!(checked.unwrap(), SaveResult::Written);
    }
    for page in pages() {
        let written = ops::import_blocks(&store, page, NOW).await;
        assert_eq!(written.unwrap(), SaveResult::Written);
    }
    let committed = ops::commit_import(&store, import(5, &[2, 3]), NOW).await;

    assert_eq!(begun.unwrap(), SaveResult::Written);
    assert_eq!(committed.unwrap(), SaveResult::Written);
    assert_eq!(
        stored_record(&store).await,
        (DataVersion(6), "imported".into())
    );
    let expected = vec![
        (2, 5, b"imported 2".to_vec()),
        (3, 1, b"imported 3".to_vec()),
    ];
    assert_eq!(stored_blocks(&store).await, expected);
}

#[tokio::test]
async fn import_with_a_wrong_expected_version_writes_nothing() {
    let store = store().await;
    ops::save_player(&store, player(FIRST, 5, "live"), NOW)
        .await
        .unwrap();
    let wrong = ops::commit_import(&store, import(4, &[]), NOW)
        .await
        .unwrap();
    assert_eq!(
        wrong,
        SaveResult::Stale {
            stored: DataVersion(5)
        }
    );
    assert_eq!(
        store
            .load_player(FIRST)
            .await
            .unwrap()
            .unwrap()
            .summary
            .nickname,
        "live"
    );

    let right = ops::commit_import(&store, import(5, &[]), NOW)
        .await
        .unwrap();
    assert_eq!(right, SaveResult::Written);
    let stored = store.load_player(FIRST).await.unwrap().unwrap();
    assert_eq!(
        (stored.data_version, stored.summary.level),
        (DataVersion(6), 9)
    );
    let again = ops::commit_import(&store, import(5, &[]), NOW)
        .await
        .unwrap();
    assert_eq!(
        again,
        SaveResult::Stale {
            stored: DataVersion(6)
        }
    );
}

#[tokio::test]
async fn a_banned_uid_is_answered_black_uid() {
    let store = store().await;
    let uid = uid_for(&store, 1).await;
    let row = ops::ban(&store, uid, UnixMillis(NOW.0 + 1), "spam")
        .await
        .unwrap();
    assert_eq!(row.unwrap().ban_reason.as_deref(), Some("spam"));
    let outcome = ops::player_uid(&store, AccountId(1), FIRST, NOW)
        .await
        .unwrap();
    let until = UnixMillis(NOW.0 + 1);
    let reason = "spam".to_owned();
    assert_eq!(outcome, UidOutcome::Banned { uid, until, reason });
    assert_eq!(outcome.retcode(), Retcode::BLACK_UID);
    ops::unban(&store, uid).await.unwrap();
    let lifted = ops::player_uid(&store, AccountId(1), FIRST, NOW)
        .await
        .unwrap();
    assert_eq!(
        lifted,
        UidOutcome::Ready {
            uid,
            created: false,
            finished_res_collections: Vec::new(),
        }
    );
}

#[tokio::test]
async fn an_expired_ban_no_longer_refuses() {
    let store = store().await;
    let uid = uid_for(&store, 1).await;
    ops::ban(&store, uid, NOW, "spam").await.unwrap();
    let outcome = ops::player_uid(&store, AccountId(1), FIRST, NOW)
        .await
        .unwrap();
    assert_eq!(
        outcome,
        UidOutcome::Ready {
            uid,
            created: false,
            finished_res_collections: Vec::new(),
        }
    );
}

#[tokio::test]
async fn a_ban_on_a_uid_without_a_row_reports_no_row() {
    let store = store().await;
    assert_eq!(ops::ban(&store, FIRST, NOW, "x").await.unwrap(), None);
}

#[tokio::test]
async fn a_deleted_player_is_answered_account_not_exist_until_reactivated() {
    let store = store().await;
    let uid = uid_for(&store, 1).await;
    let grace = Duration::from_secs(60);
    let row = ops::delete_player(&store, uid, NOW, grace)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.deleted_at, Some(NOW));
    assert_eq!(row.purge_after, Some(UnixMillis(NOW.0 + 60_000)));
    let outcome = ops::player_uid(&store, AccountId(1), FIRST, NOW)
        .await
        .unwrap();
    assert_eq!(outcome, UidOutcome::Deleted);
    assert_eq!(outcome.retcode(), Retcode::ACCOUNT_NOT_EXIST);

    let back = ops::reactivate_player(&store, uid, NOW)
        .await
        .unwrap()
        .unwrap();
    assert_eq!((back.deleted_at, back.purge_after), (None, None));
    let outcome = ops::player_uid(&store, AccountId(1), FIRST, NOW)
        .await
        .unwrap();
    assert_eq!(
        outcome,
        UidOutcome::Ready {
            uid,
            created: false,
            finished_res_collections: Vec::new(),
        }
    );
}

#[tokio::test]
async fn a_reactivate_once_the_grace_has_ended_is_refused_and_leaves_the_player_deleted() {
    let store = store().await;
    let uid = uid_for(&store, 1).await;
    ops::delete_player(&store, uid, NOW, Duration::from_secs(60))
        .await
        .unwrap();
    let ended = UnixMillis(NOW.0 + 60_000);
    let refused = ops::reactivate_player(&store, uid, ended).await.unwrap();
    assert_eq!(refused, None);
    let row = store.uid_row(uid).await.unwrap().unwrap();
    assert_eq!((row.deleted_at, row.purge_after), (Some(NOW), Some(ended)));
    let outcome = ops::player_uid(&store, AccountId(1), FIRST, ended)
        .await
        .unwrap();
    assert_eq!(outcome, UidOutcome::Deleted);
}

/// Stands in for a purge committing between the grace check and the reactivate's update.
const PURGE_BEFORE_REACTIVATE: &str = "CREATE TRIGGER purge_first \
    BEFORE UPDATE OF deleted_at ON player_uid WHEN NEW.deleted_at IS NULL BEGIN \
    UPDATE player_uid SET purge_after = NULL WHERE uid = OLD.uid; SELECT RAISE(IGNORE); END";

#[tokio::test]
async fn a_reactivate_that_loses_to_the_purge_is_refused() {
    let path = std::env::temp_dir().join(format!("open-shen-dbgate-ops-{}.db", std::process::id()));
    let url = format!("sqlite://{}", path.display());
    let config = DatabaseConfig {
        url: url.clone(),
        ..DatabaseConfig::default()
    };
    let store = Store::connect(&config).await.unwrap();
    let uid = uid_for(&store, 1).await;
    ops::delete_player(&store, uid, NOW, Duration::from_secs(60))
        .await
        .unwrap();
    let pool = sqlx::SqlitePool::connect(&url).await.unwrap();
    sqlx::raw_sql(PURGE_BEFORE_REACTIVATE)
        .execute(&pool)
        .await
        .unwrap();

    let refused = ops::reactivate_player(&store, uid, NOW).await.unwrap();
    pool.close().await;
    store.close().await;
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
    }
    assert_eq!(refused, None);
}

/// Six bytes, off the 4-byte id stride: a hand-edited or half-restored row.
const CORRUPT_FINISHED: &str = "UPDATE player SET finished_res_collections = x'010203040506'";

#[tokio::test]
async fn a_corrupt_finished_res_collections_column_answers_none_and_still_imports() {
    let path = std::env::temp_dir().join(format!(
        "open-shen-dbgate-ops-finished-{}.db",
        std::process::id()
    ));
    let url = format!("sqlite://{}", path.display());
    let config = DatabaseConfig {
        url: url.clone(),
        ..DatabaseConfig::default()
    };
    let store = Store::connect(&config).await.unwrap();
    let uid = uid_for(&store, 1).await;
    ops::save_player(&store, player(uid, 1, "Aether"), NOW)
        .await
        .unwrap();
    let pool = sqlx::SqlitePool::connect(&url).await.unwrap();
    sqlx::raw_sql(CORRUPT_FINISHED)
        .execute(&pool)
        .await
        .unwrap();

    let outcome = ops::player_uid(&store, AccountId(1), FIRST, NOW).await;
    let import = ImportRequest {
        uid,
        expected: DataVersion(1),
        summary: PlayerSummary {
            nickname: "imported".into(),
            level: 9,
        },
        blob: SealedBlob::seal(BlobKind::Player, b"imported").unwrap(),
        block_ids: Vec::new(),
    };
    let imported = ops::commit_import(&store, import, NOW).await;
    pool.close().await;
    store.close().await;
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
    }

    assert_eq!(
        outcome.unwrap(),
        UidOutcome::Ready {
            uid,
            created: false,
            finished_res_collections: Vec::new(),
        }
    );
    assert_eq!(imported.unwrap(), SaveResult::Written);
}

#[tokio::test]
async fn an_import_keeps_the_stored_finished_res_collections() {
    let store = store().await;
    let uid = uid_for(&store, 1).await;
    let saved = PlayerWrite {
        finished_res_collections: vec![1001, 1002],
        ..player(uid, 1, "Aether")
    };
    ops::save_player(&store, saved, NOW).await.unwrap();
    let import = ImportRequest {
        uid,
        expected: DataVersion(1),
        summary: PlayerSummary {
            nickname: "imported".into(),
            level: 9,
        },
        blob: SealedBlob::seal(BlobKind::Player, b"imported").unwrap(),
        block_ids: Vec::new(),
    };
    let imported = ops::commit_import(&store, import, NOW).await.unwrap();
    assert_eq!(imported, SaveResult::Written);

    let finished = store.player_finished_res_collections(uid).await.unwrap();
    assert_eq!(finished, [1001, 1002]);
}

#[tokio::test]
async fn reactivating_a_player_that_is_not_deleted_answers_its_standing() {
    let store = store().await;
    let uid = uid_for(&store, 1).await;
    let row = ops::reactivate_player(&store, uid, NOW)
        .await
        .unwrap()
        .unwrap();
    assert_eq!((row.deleted_at, row.purge_after), (None, None));
}

#[tokio::test]
async fn a_deleted_player_is_purged_after_the_grace_and_keeps_its_uid() {
    let store = store().await;
    let uid = uid_for(&store, 1).await;
    ops::save_player(&store, player(uid, 1, "gone"), NOW)
        .await
        .unwrap();
    ops::delete_player(&store, uid, NOW, Duration::from_secs(60))
        .await
        .unwrap();
    assert!(
        store
            .purge_due_players(UnixMillis(NOW.0 + 59_999))
            .await
            .unwrap()
            .is_empty()
    );
    let purged = store
        .purge_due_players(UnixMillis(NOW.0 + 60_000))
        .await
        .unwrap();
    assert_eq!(purged, [uid]);

    assert_eq!(store.load_player(uid).await.unwrap(), None);
    let outcome = ops::player_uid(&store, AccountId(1), FIRST, NOW)
        .await
        .unwrap();
    assert_eq!(outcome, UidOutcome::Deleted);
    let refused = ops::reactivate_player(&store, uid, NOW).await.unwrap();
    assert_eq!(refused, None);
    let row = store.uid_row(uid).await.unwrap().unwrap();
    assert!(row.deleted_at.is_some());
    assert_eq!(uid_for(&store, 2).await, Uid(uid.0 + 1));
}

#[tokio::test]
async fn the_purge_removes_dead_offline_ops() {
    let store = store().await;
    let uid = uid_for(&store, 1).await;
    store
        .park_offline_op(&parked(uid, 1, "bad item"))
        .await
        .unwrap();
    ops::delete_player(&store, uid, NOW, Duration::from_secs(1))
        .await
        .unwrap();
    store
        .purge_due_players(UnixMillis(NOW.0 + 1000))
        .await
        .unwrap();
    let dead = ops::dead_offline_ops(&store, None, (Uid(0), OfflineOpSeq(0)), 10)
        .await
        .unwrap();
    assert!(dead.is_empty());
}

#[tokio::test]
async fn gacha_records_list_newest_first_in_pages() {
    let store = store().await;
    wishes(&store, FIRST, &[1, 2, 3], 100).await;
    wishes(&store, FIRST, &[4, 5], 200).await;
    let items = |rows: Vec<open_shen_data::GachaRecordRow>| -> Vec<u32> {
        rows.iter().map(|row| row.item_id.0).collect()
    };
    let (first, more) = ops::gacha_records(&store, FIRST, &[301], 0, 2, UnixMillis(0))
        .await
        .unwrap();
    assert_eq!((items(first), more), (vec![5, 4], true));
    let (last, more) = ops::gacha_records(&store, FIRST, &[301], 2, 2, UnixMillis(0))
        .await
        .unwrap();
    assert_eq!((items(last), more), (vec![1], false));
}

#[tokio::test]
async fn a_full_last_gacha_page_says_there_is_no_more() {
    let store = store().await;
    wishes(&store, FIRST, &[1, 2, 3, 4], 100).await;

    let (last, more) = ops::gacha_records(&store, FIRST, &[301], 1, 2, UnixMillis(0))
        .await
        .unwrap();

    assert_eq!(last.len(), 2);
    assert!(!more);
}

#[tokio::test]
async fn gacha_list_reads_the_page_at_offset_page_times_size() {
    let store = store().await;
    let items: Vec<u32> = (1..=50).collect();
    wishes(&store, FIRST, &items, 100).await;
    let (page, more) = ops::gacha_records(&store, FIRST, &[301], 1, 20, UnixMillis(0))
        .await
        .unwrap();
    let ids: Vec<u32> = page.iter().map(|row| row.item_id.0).collect();
    assert_eq!(ids, (11..=30).rev().collect::<Vec<_>>());
    assert!(more);
    let (clamped, _) = ops::gacha_records(&store, FIRST, &[301], 0, 500, UnixMillis(0))
        .await
        .unwrap();
    assert_eq!(clamped.len(), 20);
}

#[tokio::test]
async fn gacha_records_are_kept_and_listed_from_since() {
    let store = store().await;
    wishes(&store, FIRST, &[1], 100).await;
    wishes(&store, FIRST, &[2], 300).await;
    let (recent, _) = ops::gacha_records(&store, FIRST, &[301], 0, 20, UnixMillis(200))
        .await
        .unwrap();
    assert_eq!(recent.len(), 1);
    let (all, _) = ops::gacha_records(&store, FIRST, &[301], 0, 20, UnixMillis(0))
        .await
        .unwrap();
    assert_eq!(all.len(), 2);
}

#[tokio::test]
async fn a_parked_op_lists_as_dead_with_its_reason() {
    let store = store().await;
    store
        .park_offline_op(&parked(FIRST, 4, "no item 9"))
        .await
        .unwrap();
    let dead = ops::dead_offline_ops(&store, Some(FIRST), (Uid(0), OfflineOpSeq(0)), 10)
        .await
        .unwrap();
    assert_eq!(dead, [parked(FIRST, 4, "no item 9")]);
}

#[tokio::test]
async fn parking_the_same_op_twice_changes_nothing() {
    let store = store().await;
    store
        .park_offline_op(&parked(FIRST, 4, "first"))
        .await
        .unwrap();
    store
        .park_offline_op(&parked(FIRST, 4, "second"))
        .await
        .unwrap();
    let dead = ops::dead_offline_ops(&store, None, (Uid(0), OfflineOpSeq(0)), 10)
        .await
        .unwrap();
    assert_eq!(dead.len(), 1);
    assert_eq!(dead[0].reason, "first");
}

#[tokio::test]
async fn dead_ops_of_every_uid_page_in_uid_and_seq_order() {
    let store = store().await;
    let other = Uid(FIRST.0 + 1);
    for (uid, seq) in [(other, 1), (FIRST, 9), (FIRST, 2)] {
        store.park_offline_op(&parked(uid, seq, "x")).await.unwrap();
    }
    let keys = |rows: &[DeadOfflineOpRow]| -> Vec<(u32, u64)> {
        rows.iter().map(|row| (row.uid.0, row.op.seq.0)).collect()
    };
    let first = ops::dead_offline_ops(&store, None, (Uid(0), OfflineOpSeq(0)), 2)
        .await
        .unwrap();
    assert_eq!(keys(&first), [(FIRST.0, 2), (FIRST.0, 9)]);
    let next = ops::dead_offline_ops(&store, None, (FIRST, OfflineOpSeq(9)), 2)
        .await
        .unwrap();
    assert_eq!(keys(&next), [(other.0, 1)]);
}

#[tokio::test]
async fn deleting_a_dead_op_twice_reports_false_the_second_time() {
    let store = store().await;
    store.park_offline_op(&parked(FIRST, 4, "x")).await.unwrap();
    assert!(
        store
            .delete_dead_offline_op(FIRST, OfflineOpSeq(4))
            .await
            .unwrap()
    );
    assert!(
        !store
            .delete_dead_offline_op(FIRST, OfflineOpSeq(4))
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn a_trim_moves_its_dead_seqs_to_the_dead_letter_list_and_deletes_the_rest() {
    let store = store().await;
    let uid = uid_for(&store, 1).await;
    for _ in 0..4 {
        append(&store, op(uid, 0)).await;
    }
    let trim = Trim {
        uid,
        upto: OfflineOpSeq(3),
        dead: vec![(OfflineOpSeq(2), "rejected".into())],
    };
    assert_eq!(ops::trim(&store, &trim, NOW).await.unwrap(), (3, 1));
    let (left, _) = ops::list_offline_ops(&store, uid, OfflineOpSeq(0), 10)
        .await
        .unwrap();
    assert_eq!(seqs(&left), [4]);
    let dead = ops::dead_offline_ops(&store, Some(uid), (Uid(0), OfflineOpSeq(0)), 10)
        .await
        .unwrap();
    assert_eq!(
        (dead[0].op.seq, dead[0].reason.as_str()),
        (OfflineOpSeq(2), "rejected")
    );
}

#[tokio::test]
async fn a_retried_trim_with_dead_seqs_parks_nothing_twice() {
    let store = store().await;
    let uid = uid_for(&store, 1).await;
    for _ in 0..2 {
        append(&store, op(uid, 0)).await;
    }
    let trim = Trim {
        uid,
        upto: OfflineOpSeq(2),
        dead: vec![(OfflineOpSeq(1), "rejected".into())],
    };
    assert_eq!(ops::trim(&store, &trim, NOW).await.unwrap(), (2, 1));
    assert_eq!(ops::trim(&store, &trim, NOW).await.unwrap(), (0, 0));
}

#[tokio::test]
async fn a_moved_row_without_a_request_id_gets_a_replay_request() {
    let store = store().await;
    let uid = uid_for(&store, 1).await;
    append(&store, op(uid, 0)).await;
    append(&store, op(uid, 31)).await;
    let trim = Trim {
        uid,
        upto: OfflineOpSeq(2),
        dead: vec![
            (OfflineOpSeq(1), "none".into()),
            (OfflineOpSeq(2), "own".into()),
        ],
    };
    ops::trim(&store, &trim, NOW).await.unwrap();
    let dead = ops::dead_offline_ops(&store, Some(uid), (Uid(0), OfflineOpSeq(0)), 10)
        .await
        .unwrap();
    assert_ne!(dead[0].replay_request.get(), 31);
    assert_eq!(dead[1].replay_request.get(), 31);
}
