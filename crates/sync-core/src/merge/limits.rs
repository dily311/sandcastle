use super::*;

#[tokio::test]
async fn exact_materialization_boundaries_include_metadata_swipes_and_prior_bundles() {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::test_db(dir.path());
    crate::tests::init(&db).await;
    let mut domain = db.execute_read(snapshot).await.unwrap();
    let e = &mut domain.events[0];
    e.swipes.push((0, "other".into(), true));
    let mut quota = Quota {
        events: 49_999,
        bytes: 64 * 1024 * 1024 - e.row.body.len() - e.row.meta_json.len() - 5,
    };
    quota.charge(e).unwrap();
    assert_eq!((quota.events, quota.bytes), (50_000, 64 * 1024 * 1024));
    quota.bytes = 0;
    assert_eq!(quota.charge(e).unwrap_err().code(), "SYNC_BUNDLE_INVALID");
    quota.events = 0;
    quota.bytes = 64 * 1024 * 1024 - e.row.body.len() - e.row.meta_json.len();
    assert_eq!(quota.charge(e).unwrap_err().code(), "SYNC_BUNDLE_INVALID");
}

#[tokio::test]
async fn fork_depth_counts_conflict_source_dependencies() {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::test_db(dir.path());
    db.execute_write(|tx|{
    let mut parent=None;
    for i in 0..=65{
        let name=format!("syncfork-{i}");
        tx.execute("INSERT INTO story(id,title,clock_at,created_at,updated_at,conflict_source_story_id) VALUES(?,'Title',0,1,1,?)",(&name,parent))?;
        parent=Some(name);
        if i==64{snapshot(tx)?;}
    }
    assert_eq!(snapshot(tx).unwrap_err().code(),"SYNC_BUNDLE_INVALID");
    Ok(())
 }).await.unwrap()
}
