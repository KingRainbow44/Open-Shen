use std::sync::Arc;

use open_shen_data::{AuditFilter, AuditRow, DatabaseConfig, Store};
use open_shen_sdk::audit::Audit;
use open_shen_types::UnixMillis;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;
const NOW: UnixMillis = UnixMillis(400 * DAY_MS);

async fn audit(keep_days: u32) -> Audit {
    let config = DatabaseConfig {
        url: "sqlite::memory:".into(),
        ..DatabaseConfig::default()
    };
    Audit::new(Arc::new(Store::connect(&config).await.unwrap()), keep_days)
}

fn row(at: UnixMillis) -> AuditRow {
    AuditRow {
        id: 0,
        at,
        caller: "console 1".into(),
        op: "ban".into(),
        region: "dev".into(),
        target_uid: None,
        outcome: "ok".into(),
        line: String::new(),
        canonical_line: String::new(),
    }
}

async fn kept(audit: &Audit) -> Vec<UnixMillis> {
    let rows = audit.list(AuditFilter::default()).await.unwrap();
    rows.into_iter().map(|row| row.at).collect()
}

#[tokio::test]
async fn the_sweep_deletes_audit_rows_older_than_the_retention() {
    let audit = audit(30).await;
    let edge = UnixMillis(NOW.0 - 30 * DAY_MS);
    for at in [UnixMillis(edge.0 - 1), edge, NOW] {
        audit.append(&row(at)).await.unwrap();
    }
    assert_eq!(audit.sweep(NOW).await.unwrap(), 1);
    assert_eq!(kept(&audit).await, vec![NOW, edge]);
}

#[tokio::test]
async fn a_zero_retention_keeps_audit_rows_forever() {
    let audit = audit(0).await;
    audit.append(&row(UnixMillis(1))).await.unwrap();
    assert_eq!(audit.sweep(NOW).await.unwrap(), 0);
    assert_eq!(kept(&audit).await, vec![UnixMillis(1)]);
}
