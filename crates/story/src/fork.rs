use rusqlite::{params, OptionalExtension};

use crate::{read::LINE, Error, Result, Store};

impl Store {
    pub fn fork(&mut self, story: &str, at_seq: i64) -> Result<String> {
        let sql = format!(
            "{LINE}
            INSERT INTO story(id, title, parent, fork_seq, clock_mode, clock_at, meta)
            SELECT lower(hex(randomblob(16))), s.title, s.id, e.seq, s.clock_mode, e.at, s.meta
            FROM line l JOIN event e ON e.story = l.id AND e.seq <= l.upto
            JOIN story s ON s.id = ?1
            WHERE e.seq = ?2
            RETURNING id"
        );
        self.0
            .query_row(&sql, params![story, at_seq], |row| row.get(0))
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
        let child = db.fork("root", 2)?;
        db.append("root", message("original", &["b"]))?;
        assert!(matches!(db.fork(&child, 3), Err(Error::MissingEvent)));
        assert_eq!(db.append(&child, message("child", &["a"]))?, 3);
        let nested = db.fork(&child, 1)?;
        assert_eq!(db.append(&nested, message("nested", &["b"]))?, 2);
        let line = db.line(&nested)?;
        assert_eq!(line.len(), 2);
        assert_eq!(line[0].story, "root");
        assert_eq!(line[1].at, NOW);
        assert_eq!(line[1].body, "nested");
        assert_eq!(db.view(&nested, &["a"])?.len(), 1);
        assert_eq!(db.view(&child, &["b"])?.len(), 1);
        assert_eq!(db.view("root", &["b"])?[1].body, "original");
        let count: i64 =
            db.0.query_row("SELECT count(*) FROM event", [], |row| row.get(0))?;
        assert_eq!(count, 5);
        Ok(())
    }
}
