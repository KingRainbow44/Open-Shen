use open_shen_common::proto::BlueprintBin;
use open_shen_data::DataVersion;
use open_shen_transport::proto::{
    DeleteBlueprintReq, DeleteBlueprintRsp, LookupBlueprintReq, LookupBlueprintRsp,
    PublishBlueprintReq, PublishBlueprintRsp, UpdateBlueprintReq, UpdateBlueprintRsp,
};
use open_shen_transport::{Broker, ClockOffset};
use open_shen_types::Retcode;
use tracing::warn;

use super::index::{MAX_LAYOUT, ShareCode};
use crate::lease::Owned;
use crate::service::Fail;
use crate::store::blobs::{BlobKind, BlobStore, StoreError, Versioned};

/// Draws before answering `HOME_BLUEPRINT_GEN_SHARE_CODE_FAIL`. One taken key in 2^32 is rare.
const MAX_DRAWS: usize = 8;

/// The region's share code index on partition 0.
///
/// No cache, every call goes to dbgate.
pub(crate) struct BlueprintService {
    store: BlobStore,
    clock: ClockOffset,
}

impl BlueprintService {
    pub(crate) fn new(broker: Broker, clock: ClockOffset, owned: Owned) -> Self {
        Self { store: BlobStore::new(broker, owned), clock }
    }

    pub(crate) async fn publish(
        &self,
        request: PublishBlueprintReq,
    ) -> Result<PublishBlueprintRsp, Fail> {
        self.publish_drawing(request, rand::random).await
    }

    async fn publish_drawing(
        &self,
        request: PublishBlueprintReq,
        mut draw: impl FnMut() -> u32,
    ) -> Result<PublishBlueprintRsp, Fail> {
        if request.arrangement.len() > MAX_LAYOUT {
            return Ok(publish_answer(Retcode::FAIL, String::new()));
        }

        let value = BlueprintBin {
            owner_uid: request.uid,
            module_id: request.module_id,
            scene_id: request.scene_id,
            block_id: request.block_id,
            arrangement: request.arrangement,
            published_at_ms: self.clock.now().0,
            ..BlueprintBin::default()
        };
        let mut record = Versioned { value, version: DataVersion(0) };
        for _ in 0..MAX_DRAWS {
            let code = ShareCode(draw());
            let created = self
                .store
                .create(BlobKind::Blueprint, 0, code.0, &mut record)
                .await;
            match created {
                Ok(()) => return Ok(publish_answer(Retcode::SUCC, code.to_text())),
                Err(StoreError::Stale { .. }) => continue,
                Err(error) => {
                    self.forget_unsaved(code, &record.value).await;
                    return Err(error.into());
                }
            }
        }

        Ok(publish_answer(
            Retcode::HOME_BLUEPRINT_GEN_SHARE_CODE_FAIL,
            String::new(),
        ))
    }

    /// Best effort: another dbgate may still land the lost save after this delete.
    async fn forget_unsaved(&self, code: ShareCode, ours: &BlueprintBin) {
        let held = self
            .store
            .load::<BlueprintBin>(BlobKind::Blueprint, 0, code.0)
            .await;
        let cleaned = match held {
            // The key may belong to another publish by now, so only our own record goes.
            Ok(held) if held.value == *ours => {
                let delete = self
                    .store
                    .delete(BlobKind::Blueprint, 0, code.0, held.version);
                delete.await
            }
            Ok(_) => return,
            Err(error) => Err(error),
        };
        if let Err(cleanup) = cleaned {
            warn!(
                "blueprint {} may be left unreachable: {cleanup}",
                code.to_text()
            );
        }
    }

    pub(crate) async fn lookup(
        &self,
        request: LookupBlueprintReq,
    ) -> Result<LookupBlueprintRsp, Fail> {
        let found = match ShareCode::parse(&request.share_code) {
            Some(code) => self.find(code).await?,
            None => None,
        };
        let retcode = match found {
            Some(_) => Retcode::SUCC,
            None => Retcode::HOME_BLUEPRINT_NOT_EXIST,
        };
        Ok(LookupBlueprintRsp {
            retcode: retcode.0,
            blueprint: found,
            ..LookupBlueprintRsp::default()
        })
    }

    /// An unknown or unparsable code is already gone, so it answers `SUCC`.
    pub(crate) async fn delete(
        &self,
        request: DeleteBlueprintReq,
    ) -> Result<DeleteBlueprintRsp, Fail> {
        let retcode = self.delete_owned(&request).await?;
        Ok(DeleteBlueprintRsp {
            retcode: retcode.0,
            ..DeleteBlueprintRsp::default()
        })
    }

    async fn delete_owned(&self, request: &DeleteBlueprintReq) -> Result<Retcode, Fail> {
        let Some(code) = ShareCode::parse(&request.share_code) else {
            return Ok(Retcode::SUCC);
        };

        let record = self
            .store
            .load::<BlueprintBin>(BlobKind::Blueprint, 0, code.0)
            .await?;
        if record.version == DataVersion(0) {
            return Ok(Retcode::SUCC);
        }

        if record.value.owner_uid != request.uid {
            return Ok(Retcode::FAIL);
        }

        self.store
            .delete(BlobKind::Blueprint, 0, code.0, record.version)
            .await?;

        Ok(Retcode::SUCC)
    }

    /// The owner's copy option.
    ///
    /// An unknown or unparsable code is `HOME_BLUEPRINT_NOT_EXIST`.
    pub(crate) async fn update(
        &self,
        request: UpdateBlueprintReq,
    ) -> Result<UpdateBlueprintRsp, Fail> {
        let retcode = self.update_owned(&request).await?;
        Ok(UpdateBlueprintRsp {
            retcode: retcode.0,
            ..UpdateBlueprintRsp::default()
        })
    }

    async fn update_owned(&self, request: &UpdateBlueprintReq) -> Result<Retcode, Fail> {
        let Some(code) = ShareCode::parse(&request.share_code) else {
            return Ok(Retcode::HOME_BLUEPRINT_NOT_EXIST);
        };

        let mut record = self
            .store
            .load::<BlueprintBin>(BlobKind::Blueprint, 0, code.0)
            .await?;
        if record.version == DataVersion(0) {
            return Ok(Retcode::HOME_BLUEPRINT_NOT_EXIST);
        }

        if record.value.owner_uid != request.uid {
            return Ok(Retcode::FAIL);
        }

        record.value.deny_copy = request.deny_copy;
        self.store
            .save(BlobKind::Blueprint, 0, code.0, &mut record)
            .await?;

        Ok(Retcode::SUCC)
    }

    async fn find(&self, code: ShareCode) -> Result<Option<BlueprintBin>, Fail> {
        let record = self.store.load(BlobKind::Blueprint, 0, code.0).await?;
        Ok((record.version != DataVersion(0)).then_some(record.value))
    }
}

fn publish_answer(retcode: Retcode, share_code: String) -> PublishBlueprintRsp {
    PublishBlueprintRsp {
        retcode: retcode.0,
        share_code,
        ..PublishBlueprintRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_protobuf::Message;
    use open_shen_transport::ServiceKind;
    use open_shen_transport::multi::PartitionMap;

    use super::*;
    use crate::mail::fake::{Fixture, broker};

    const OWNER: u32 = 7;

    fn service(fixture: &Fixture) -> BlueprintService {
        let multi = broker(&fixture.bus, ServiceKind::Multi, 2);
        BlueprintService::new(
            multi,
            ClockOffset::default(),
            Owned::every(PartitionMap::ALL_IN_ONE),
        )
    }

    fn row(key: u32) -> (u32, u32, u32) {
        (8, 0, key)
    }

    fn layout(size: usize) -> PublishBlueprintReq {
        PublishBlueprintReq {
            uid: OWNER,
            module_id: 3,
            scene_id: 2001,
            block_id: 2,
            arrangement: vec![1; size],
            ..PublishBlueprintReq::default()
        }
    }

    fn stored(fixture: &Fixture, key: u32) -> Option<BlueprintBin> {
        let db = fixture.db();
        let (_, blob) = db.rows.get(&row(key))?;
        Some(BlueprintBin::decode(blob).unwrap())
    }

    fn drawing(keys: &[u32]) -> impl FnMut() -> u32 + '_ {
        let mut keys = keys.iter();
        move || *keys.next().expect("no more draws planned")
    }

    async fn published(service: &BlueprintService, key: u32) -> String {
        let answer = service.publish_drawing(layout(16), drawing(&[key])).await;
        answer.unwrap().share_code
    }

    fn lookup(code: &str) -> LookupBlueprintReq {
        LookupBlueprintReq {
            uid: 9,
            share_code: code.into(),
            ..LookupBlueprintReq::default()
        }
    }

    fn update(uid: u32, code: &str, deny_copy: bool) -> UpdateBlueprintReq {
        UpdateBlueprintReq {
            uid,
            share_code: code.into(),
            deny_copy,
            ..UpdateBlueprintReq::default()
        }
    }

    fn delete(uid: u32, code: &str) -> DeleteBlueprintReq {
        DeleteBlueprintReq {
            uid,
            share_code: code.into(),
            ..DeleteBlueprintReq::default()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_publish_draws_again_when_the_key_is_taken() {
        let fixture = Fixture::new().await;
        let blueprints = service(&fixture);
        assert_eq!(published(&blueprints, 5).await, "0000000005");

        let answer = blueprints
            .publish_drawing(layout(16), drawing(&[5, 1_234_567_890]))
            .await
            .unwrap();
        assert_eq!(Retcode(answer.retcode), Retcode::SUCC);
        assert_eq!(answer.share_code, "1234567890");
        let record = stored(&fixture, 1_234_567_890).unwrap();
        assert_eq!(
            (record.owner_uid, record.module_id, record.scene_id),
            (OWNER, 3, 2001)
        );
        assert_eq!(record.arrangement, vec![1; 16]);
        assert!(record.published_at_ms > 0);
        assert_eq!(fixture.db().rows[&row(1_234_567_890)].0, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn two_multis_drawing_the_same_key_hand_out_one_code_each() {
        let fixture = Fixture::new().await;
        let (first, second) = (service(&fixture), service(&fixture));
        let theirs = PublishBlueprintReq { uid: 9, ..layout(16) };

        let (mine, other) = tokio::join!(
            first.publish_drawing(layout(16), drawing(&[5, 6])),
            second.publish_drawing(theirs, drawing(&[5, 7])),
        );

        let mut codes = [mine.unwrap().share_code, other.unwrap().share_code];
        codes.sort();
        assert!(codes == ["0000000005", "0000000006"] || codes == ["0000000005", "0000000007"]);
        let owners: Vec<u32> = fixture
            .db()
            .rows
            .values()
            .map(|(_, blob)| BlueprintBin::decode(blob.as_slice()).unwrap().owner_uid)
            .collect();
        assert_eq!(owners.len(), 2);
        assert!(owners.contains(&OWNER) && owners.contains(&9));
    }

    #[tokio::test(start_paused = true)]
    async fn a_publish_that_only_draws_taken_keys_fails_to_make_a_code() {
        let fixture = Fixture::new().await;
        let blueprints = service(&fixture);
        published(&blueprints, 5).await;

        let answer = blueprints.publish_drawing(layout(16), || 5).await.unwrap();
        assert_eq!(
            Retcode(answer.retcode),
            Retcode::HOME_BLUEPRINT_GEN_SHARE_CODE_FAIL
        );
        assert!(answer.share_code.is_empty());
        assert_eq!(fixture.db().rows.len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_publish_whose_save_reply_is_lost_leaves_no_record() {
        let fixture = Fixture::new().await;
        let blueprints = service(&fixture);
        fixture.db().drop_saves = 1;

        let lost = blueprints.publish_drawing(layout(16), drawing(&[5])).await;
        assert!(lost.is_err());
        assert!(fixture.db().rows.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_publish_never_deletes_a_record_it_did_not_create() {
        let fixture = Fixture::new().await;
        let blueprints = service(&fixture);
        published(&blueprints, 5).await;
        let theirs = stored(&fixture, 5);
        fixture.db().fail_saves = 1;

        let failed = blueprints.publish_drawing(layout(32), drawing(&[5])).await;
        assert!(failed.is_err());
        assert_eq!(stored(&fixture, 5), theirs);
    }

    #[tokio::test(start_paused = true)]
    async fn a_row_the_store_holds_at_version_zero_is_a_taken_key() {
        let fixture = Fixture::new().await;
        let blueprints = service(&fixture);
        fixture.db().rows.insert(row(5), (0, vec![9]));

        let answer = blueprints
            .publish_drawing(layout(16), drawing(&[5, 6]))
            .await
            .unwrap();
        assert_eq!(answer.share_code, "0000000006");
        assert_eq!(fixture.db().rows[&row(5)], (0, vec![9]));
    }

    #[tokio::test(start_paused = true)]
    async fn a_layout_over_256_kib_is_refused_with_fail() {
        let fixture = Fixture::new().await;
        let blueprints = service(&fixture);

        let over = blueprints
            .publish_drawing(layout(MAX_LAYOUT + 1), drawing(&[5]))
            .await
            .unwrap();
        assert_eq!(Retcode(over.retcode), Retcode::FAIL);
        assert!(over.share_code.is_empty());
        assert!(fixture.db().rows.is_empty());

        let at_cap = blueprints
            .publish_drawing(layout(MAX_LAYOUT), drawing(&[6]))
            .await
            .unwrap();
        assert_eq!(at_cap.share_code, "0000000006");
    }

    #[tokio::test(start_paused = true)]
    async fn a_lookup_answers_the_published_record() {
        let fixture = Fixture::new().await;
        let blueprints = service(&fixture);
        let code = published(&blueprints, 42).await;

        let found = blueprints.lookup(lookup(&code)).await.unwrap();
        assert_eq!(Retcode(found.retcode), Retcode::SUCC);
        assert_eq!(found.blueprint, stored(&fixture, 42));
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_or_unparsable_code_is_not_found() {
        let fixture = Fixture::new().await;
        let blueprints = service(&fixture);
        published(&blueprints, 42).await;

        for code in ["0000000041", "42", "000000004x", ""] {
            let missing = blueprints.lookup(lookup(code)).await.unwrap();
            assert_eq!(
                Retcode(missing.retcode),
                Retcode::HOME_BLUEPRINT_NOT_EXIST,
                "{code:?}"
            );
            assert_eq!(missing.blueprint, None);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn only_the_owner_deletes_a_code() {
        let fixture = Fixture::new().await;
        let blueprints = service(&fixture);
        let code = published(&blueprints, 42).await;

        let refused = blueprints.delete(delete(9, &code)).await.unwrap();
        assert_eq!(Retcode(refused.retcode), Retcode::FAIL);
        assert!(stored(&fixture, 42).is_some());

        let deleted = blueprints.delete(delete(OWNER, &code)).await.unwrap();
        assert_eq!(Retcode(deleted.retcode), Retcode::SUCC);
        assert!(stored(&fixture, 42).is_none());
        let gone = blueprints.lookup(lookup(&code)).await.unwrap();
        assert_eq!(Retcode(gone.retcode), Retcode::HOME_BLUEPRINT_NOT_EXIST);
    }

    #[tokio::test(start_paused = true)]
    async fn deleting_an_unknown_code_succeeds() {
        let fixture = Fixture::new().await;
        let blueprints = service(&fixture);

        for code in ["0000000041", "not a code"] {
            let deleted = blueprints.delete(delete(OWNER, code)).await.unwrap();
            assert_eq!(Retcode(deleted.retcode), Retcode::SUCC, "{code:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_publish_keeps_the_layouts_block() {
        let fixture = Fixture::new().await;
        let blueprints = service(&fixture);
        published(&blueprints, 42).await;

        let record = stored(&fixture, 42).unwrap();
        assert_eq!(record.block_id, 2);
        assert!(!record.deny_copy);
    }

    #[tokio::test(start_paused = true)]
    async fn an_update_by_its_owner_sets_the_copy_flag() {
        let fixture = Fixture::new().await;
        let blueprints = service(&fixture);
        let code = published(&blueprints, 42).await;

        let denied = blueprints.update(update(OWNER, &code, true)).await.unwrap();
        assert_eq!(Retcode(denied.retcode), Retcode::SUCC);
        let found = blueprints.lookup(lookup(&code)).await.unwrap();
        assert!(found.blueprint.unwrap().deny_copy);

        let allowed = blueprints
            .update(update(OWNER, &code, false))
            .await
            .unwrap();
        assert_eq!(Retcode(allowed.retcode), Retcode::SUCC);
        assert!(!stored(&fixture, 42).unwrap().deny_copy);
        assert_eq!(stored(&fixture, 42).unwrap().arrangement, vec![1; 16]);
    }

    #[tokio::test(start_paused = true)]
    async fn an_update_of_an_unknown_or_unowned_code_is_refused() {
        let fixture = Fixture::new().await;
        let blueprints = service(&fixture);
        let code = published(&blueprints, 42).await;

        for unknown in ["0000000041", "not a code"] {
            let missing = blueprints.update(update(OWNER, unknown, true)).await;
            let retcode = Retcode(missing.unwrap().retcode);
            assert_eq!(retcode, Retcode::HOME_BLUEPRINT_NOT_EXIST, "{unknown:?}");
        }
        let unowned = blueprints.update(update(9, &code, true)).await.unwrap();
        assert_eq!(Retcode(unowned.retcode), Retcode::FAIL);
        assert!(!stored(&fixture, 42).unwrap().deny_copy);
    }
}
