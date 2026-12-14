use rusqlite::{params, OptionalExtension};

use crate::{
    clock,
    read::{LINE, WINS},
    Error, Result, Store,
};

impl Store {
    pub fn fork(&mut self, story: &str, at_seq: i64, now_real: &str) -> Result<String> {
        clock::parse(now_real)?;
        let sql = format!(
            "{LINE}
            INSERT INTO story(id, title, parent, fork_seq, clock_mode, clock_driver, clock_at,
                              clock_anchor_real_at, clock_paused, clock_cap_hours,
                              cache_epoch, cache_compressed_through_seq, meta)
            SELECT lower(hex(randomblob(16))), s.title, s.id, e.seq, s.clock_mode, s.clock_driver, e.at,
                   CASE s.clock_driver WHEN 'realtime' THEN ?3 ELSE s.clock_anchor_real_at END,
                   s.clock_paused, s.clock_cap_hours,
                   s.cache_epoch, min(s.cache_compressed_through_seq, e.seq), s.meta
            FROM line l JOIN event e ON e.story = l.id AND e.seq = ?2 AND e.seq <= l.upto
            JOIN story s ON s.id = ?1
            WHERE {WINS} AND e.deleted = 0 AND s.deleted = 0 AND s.purged = 0
            RETURNING id"
        );
        self.0
            .query_row(&sql, params![story, at_seq, now_real], |row| row.get(0))
            .optional()?
            .ok_or(Error::MissingEvent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{message, store, NOW};

    #[test]
    fn nested_fork_can_cut_before_its_parent_fork() -> Result<()> {
        let mut db = store()?;
        db.append("root", message("first", &["a", "b"]))?;
        db.next_day("root", NOW, &["a"])?;
        let child = db.fork("root", 2, NOW)?;
        db.append("root", message("original", &["b"]))?;
        assert!(matches!(db.fork(&child, 3, NOW), Err(Error::MissingEvent)));
        assert_eq!(db.append(&child, message("child", &["a"]))?, 3);
        let nested = db.fork(&child, 1, NOW)?;
        assert_eq!(db.append(&nested, message("nested", &["b"]))?, 2);
        let line = db.line(&nested)?;
        assert_eq!(line.len(), 2);
        assert_eq!(line[0].story, "root");
        assert_eq!(line[1].at, NOW);
        assert_eq!(line[1].body, "nested");
        assert_eq!(db.view(&nested, &["a"])?.len(), 1);
        assert_eq!(db.view(&child, &["b"])?.len(), 1);
        assert_eq!(db.view("root", &["b"])?[1].body, "original");
        let count: i64 = db.0.query_row("SELECT count(*) FROM event", [], |row| row.get(0))?;
        assert_eq!(count, 5);
        Ok(())
    }

    #[test]
    fn scene_fork_inherits_story_metadata_and_keeps_parent_events_linked() -> Result<()> {
        let mut db = store()?;
        db.create_scene_story(
            &crate::StoryInfo {
                pinned: false,
                id: "scene".into(),
                title: "Scene".into(),
                persona: Some("a".into()),
                people: vec!["b".into()],
                preset: Some("preset".into()),
                profile: Some("profile".into()),
            },
            NOW,
        )?;
        assert_eq!(db.person_story_count("b")?, 1);
        db.append("scene", message("parent", &["a", "b"]))?;
        let child = db.fork("scene", 1, NOW)?;
        let info = db.story_info(&child)?.unwrap();
        assert_eq!(info.persona.as_deref(), Some("a"));
        assert_eq!(info.people, ["b"]);
        assert_eq!(info.preset.as_deref(), Some("preset"));
        assert_eq!(info.profile.as_deref(), Some("profile"));
        assert!(db.line(&child)?.iter().all(|event| event.story != child));
        db.append(&child, message("child first", &["a", "b"]))?;
        let tree = db.list_branches("scene")?;
        assert_eq!(tree.children.len(), 1);
        assert_eq!(tree.children[0].fork_seq.as_deref(), Some("1"));
        assert_eq!(tree.children[0].preview.as_deref(), Some("child first"));
        assert_eq!(db.person_story_count("b")?, 2);
        db.delete_story(&child)?;
        assert_eq!(db.person_story_count("b")?, 1);
        assert!(db.list_branches("scene")?.children.is_empty());
        Ok(())
    }

    #[test]
    fn fork_bookmarks_include_only_marks_before_the_fork_point() -> Result<()> {
        let mut db = store()?;
        db.append("root", message("first", &["a", "b"]))?;
        db.append("root", message("second", &["a", "b"]))?;
        db.add_bookmark("root", 1, Some("keep"))?;
        db.add_bookmark("root", 2, Some("exclude"))?;
        let child = db.fork("root", 1, NOW)?;
        let bookmarks = db.list_bookmarks(&child)?;
        assert_eq!(bookmarks.len(), 1);
        assert_eq!(bookmarks[0].story, "root");
        assert_eq!(bookmarks[0].seq, "1");
        assert_eq!(bookmarks[0].note.as_deref(), Some("keep"));
        Ok(())
    }
}
