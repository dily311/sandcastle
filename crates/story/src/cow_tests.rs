use crate::{
    fixture::{message, store, NOW},
    Error, NewEvent, Result,
};

#[test]
fn s10_nested_cow_edit_delete_fts_open_items_and_bookmarks() -> Result<()> {
    let mut db = store()?;
    for i in 1..=5 {
        let body = format!("a{i} unique_token_{i}");
        let mut msg = message(&body, &["a", "b"]);
        msg.actor = Some("a");
        db.append("root", msg)?;
    }
    db.add_bookmark("root", 2, Some("mark2"))?;

    let b = db.fork("root", 4, NOW)?;
    let c = db.fork(&b, 3, NOW)?;

    // 1. Edit in leaf C only creates shadow in C (total rows for seq 2 == 2).
    db.edit(&c, 2, "c")?;
    assert_eq!(db.view("root", &["a"])?[1].body, "a2 unique_token_2");
    assert_eq!(db.view(&b, &["a"])?[1].body, "a2 unique_token_2");
    assert_eq!(db.view(&c, &["a"])?[1].body, "c");
    let seq2_rows: i64 = db.0.query_row("SELECT count(*) FROM event WHERE seq = 2", [], |r| r.get(0))?;
    assert_eq!(seq2_rows, 2);

    // 2. Edit in root A preserves pre-mutation snapshot for direct child B; C stays "c".
    db.edit("root", 2, "a")?;
    assert_eq!(db.view("root", &["a"])?[1].body, "a");
    let b_line = db.line(&b)?;
    let b_seq2 = b_line.iter().find(|e| e.seq == 2).unwrap();
    assert_eq!(b_seq2.story, b);
    assert_eq!(b_seq2.body, "a2 unique_token_2");
    assert_eq!(db.view(&c, &["a"])?[1].body, "c");

    // Bookmark on A's seq 2 was preserved to B's shadow; list_bookmarks(B) returns 1 row owned by B.
    let b_marks = db.list_bookmarks(&b)?;
    assert_eq!(b_marks.len(), 1);
    assert_eq!(b_marks[0].story, b);
    assert_eq!(b_marks[0].seq, "2");
    assert_eq!(b_marks[0].note.as_deref(), Some("mark2"));

    // 3. Delete in middle branch B preserves pre-delete snapshot for C, hides seq 1 in B,
    //    and suppresses ancestor A's FTS entry in recall(B) (0 FTS resurrection).
    db.delete(&b, 1)?;
    assert_eq!(db.view("root", &["a"])?[0].seq, 1);
    assert_eq!(db.view(&c, &["a"])?[0].seq, 1);
    assert_eq!(db.view(&c, &["a"])?[0].story, c);
    assert!(db.view(&b, &["a"])?.iter().all(|e| e.seq != 1));
    assert!(
        db.recall(&b, &["a"], "unique_token_1", 10)?.is_empty(),
        "deleted shadow in B must suppress ancestor FTS hit"
    );
    assert_eq!(db.recall("root", &["a"], "unique_token_1", 10)?.len(), 1);
    assert_eq!(db.recall(&c, &["a"], "unique_token_1", 10)?.len(), 1);

    // 4. Appending to B and C never collides with fork_seq despite shadows.
    assert_eq!(db.append(&b, message("b5", &["a", "b"]))?, 5);
    assert_eq!(db.append(&c, message("c4", &["a", "b"]))?, 4);

    // 5. Forking B at deleted seq 1 fails with MissingEvent.
    assert!(matches!(db.fork(&b, 1, NOW), Err(Error::MissingEvent)));

    // 6. Deleting seq 2 in B clears B's bookmark while A's and C's stay intact.
    db.delete(&b, 2)?;
    assert!(db.list_bookmarks(&b)?.is_empty());
    assert_eq!(db.list_bookmarks("root")?.len(), 1);
    assert_eq!(db.list_bookmarks(&c)?.len(), 1);
    Ok(())
}

#[test]
fn s10_cow_isolates_open_items_chapters_candidates_and_hidden() -> Result<()> {
    let mut db = store()?;
    let m1 = db.append("root", message("base reply", &["a", "b"]))?;
    let open_ev = NewEvent::new(NOW, "scene", "open", "promise:bookstore\nmeet at bookstore", &["a", "b"]);
    let open_seq = db.append("root", open_ev)?;
    let chap_seq = db.split_chapter("root", m1, "Chapter 1", &["a", "b"], NOW)?;

    let b = db.fork("root", chap_seq, NOW)?;

    // Deleting open item and chapter in B does not affect A.
    db.delete(&b, open_seq)?;
    db.delete(&b, chap_seq)?;
    assert!(db.open_items(&b, &["a"])?.is_empty());
    assert_eq!(db.open_items("root", &["a"])?.len(), 1);
    assert!(db.chapters(&b, &["a"])?.is_empty());
    assert_eq!(db.chapters("root", &["a"])?.len(), 1);

    // Adding/choosing candidates and toggling hidden in B do not affect A.
    db.add_candidate(&b, m1, "branch alt reply")?;
    assert_eq!(db.view(&b, &["a"])?[0].body, "branch alt reply");
    assert_eq!(db.view("root", &["a"])?[0].body, "base reply");

    db.set_message_hidden(&b, m1, true)?;
    assert!(db.view(&b, &["a"])?.is_empty());
    assert_eq!(db.view("root", &["a"])?.len(), 3);
    Ok(())
}
