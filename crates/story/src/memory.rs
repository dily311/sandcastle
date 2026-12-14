use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{
    clock,
    read::{LINE, WINS},
    Event, Result, Store,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecallHit {
    pub story: String,
    pub seq: String,
    pub at: String,
    pub body: String,
    pub relative_time: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OpenItem {
    pub id: String,
    pub text: String,
    pub seq: String,
    pub at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Diary {
    pub story: String,
    pub person: String,
    pub day: String,
    pub text: String,
    pub source_key: String,
    pub pinned: bool,
    pub edited: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DiaryBundle {
    pub story: String,
    pub person: String,
    pub level: String,
    pub period: String,
    pub text: String,
    pub source_key: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DiaryBundleSource {
    pub level: String,
    pub period: String,
    pub source_key: String,
    pub prompt_text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Chapter {
    pub story: String,
    pub seq: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MemoryBlock {
    pub text: String,
    pub char_count: usize,
    pub used: Vec<UsedMemory>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UsedMemory {
    pub id: String,
    pub label: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryRow {
    pub id: String,
    pub label: String,
    pub reason: String,
    pub text: String,
}

impl Store {
    pub fn chapters(&self, story: &str, viewers: &[&str]) -> Result<Vec<Chapter>> {
        Ok(Self::chapters_in(&self.view(story, viewers)?))
    }

    fn chapters_in(events: &[Event]) -> Vec<Chapter> {
        let mut latest = std::collections::BTreeMap::<i64, Chapter>::new();
        for event in events.iter().filter(|e| e.kind == "chapter") {
            let boundary = event.meta["boundarySeq"].as_i64().unwrap_or(event.seq);
            latest.insert(
                boundary,
                Chapter {
                    story: event.story.clone(),
                    seq: boundary.to_string(),
                    title: event.body.clone(),
                },
            );
        }
        latest.into_values().collect()
    }

    pub fn split_chapter(&mut self, story: &str, seq: i64, title: &str, audience: &[&str], at: &str) -> Result<i64> {
        if !self.line(story)?.iter().any(|event| event.seq == seq && !event.deleted) {
            return Err(crate::Error::MissingEvent);
        }
        let mut event = crate::NewEvent::new(at, "scene", "chapter", title, audience);
        event.meta = serde_json::json!({"boundarySeq":seq,"edit":true});
        let chapter_seq = self.append(story, event)?;
        // Automatically expire active non-pinned `intent` and `rule` notes scoped to the closed chapter.
        let _ = self.expire_short_term_on_chapter(story, seq)?;
        Ok(chapter_seq)
    }

    pub fn rename_chapter(&mut self, story: &str, seq: i64, title: &str, audience: &[&str], at: &str) -> Result<i64> {
        let chapter = self
            .chapters(story, audience)?
            .into_iter()
            .find(|item| item.seq == seq.to_string())
            .ok_or(crate::Error::MissingEvent)?;
        let mut event = crate::NewEvent::new(at, "scene", "chapter", title, audience);
        event.meta = serde_json::json!({"boundarySeq":seq,"edit":true,"previousTitle":chapter.title});
        self.append(story, event)
    }

    pub fn save_chapter_summary(&mut self, story: &str, person: &str, chapter_seq: i64, source_key: &str, text: &str) -> Result<()> {
        self.0.execute("INSERT INTO chapter_summary_cache(story,person,chapter_seq,source_key,text) VALUES(?,?,?,?,?) ON CONFLICT(story,person,chapter_seq) DO UPDATE SET source_key=excluded.source_key,text=excluded.text", params![story,person,chapter_seq,source_key,text])?;
        Ok(())
    }

    pub fn chapter_summary(&self, story: &str, person: &str, chapter_seq: i64, source_key: &str) -> Result<Option<String>> {
        Ok(self
            .0
            .query_row(
                "SELECT text FROM chapter_summary_cache WHERE story=? AND person=? AND chapter_seq=? AND source_key=?",
                params![story, person, chapter_seq, source_key],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn recall(&self, story: &str, viewers: &[&str], query: &str, limit: usize) -> Result<Vec<RecallHit>> {
        let Some((first, rest)) = viewers.split_first() else { return Ok(Vec::new()) };
        let (match_query, short_terms) = fts_query(query);
        if match_query.is_none() && short_terms.is_empty() {
            return Ok(Vec::new());
        }
        let now_clock = match self.story_clock(story, &chrono::Utc::now().to_rfc3339())? {
            Some(at) => at,
            None => return Ok(Vec::new()),
        };
        let mut sql = format!(
            "{LINE}
             SELECT e.story, e.seq, e.at, e.body
             FROM event_fts_map m
             JOIN line l ON l.id = m.story AND m.seq <= l.upto
             JOIN event e ON e.story = m.story AND e.seq = m.seq
             JOIN story s ON s.id = ?1 AND s.deleted=0 AND s.purged=0
             JOIN event_audience a ON a.story=e.story AND a.seq=e.seq AND a.person=?2
             WHERE {WINS} AND e.deleted=0 AND coalesce(json_extract(e.meta,'$.hidden'),0)=0 AND e.kind NOT IN ('presence','thread')
               AND ((?3 <> '' AND m.id IN (SELECT rowid FROM event_body_fts WHERE event_body_fts MATCH ?3))"
        );
        let mut args = vec![story.to_owned(), (*first).to_owned(), match_query.unwrap_or_default()];
        for term in short_terms {
            sql.push_str(&format!(" OR instr(e.body, ?{}) > 0", args.len() + 1));
            args.push(term);
        }
        sql.push(')');
        for (index, _) in rest.iter().enumerate() {
            sql.push_str(&format!(
                " AND EXISTS (SELECT 1 FROM event_audience v{index} WHERE v{index}.story=e.story AND v{index}.seq=e.seq AND v{index}.person=?{})",
                args.len() + 1
            ));
            args.push((*rest[index]).to_owned());
        }
        sql.push_str(" ORDER BY e.seq DESC LIMIT ?");
        args.push(limit.to_string());
        let mut stmt = self.0.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(args.iter()), |row| {
            let at: String = row.get(2)?;
            let days = clock::elapsed(&at, &now_clock).map(|duration| duration.num_days().max(0)).unwrap_or(0);
            Ok(RecallHit {
                story: row.get(0)?,
                seq: row.get::<_, i64>(1)?.to_string(),
                at: at.clone(),
                body: row.get(3)?,
                relative_time: relative_days(days),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn open_items(&self, story: &str, viewers: &[&str]) -> Result<Vec<OpenItem>> {
        Ok(Self::open_items_in(&self.view(story, viewers)?))
    }

    fn open_items_in(events: &[Event]) -> Vec<OpenItem> {
        let mut open = std::collections::BTreeMap::<String, OpenItem>::new();
        for event in events {
            if event.kind == "open" {
                if let Some((id, text)) = event.body.split_once('\n') {
                    open.insert(
                        id.to_owned(),
                        OpenItem {
                            id: id.into(),
                            text: text.into(),
                            seq: event.seq.to_string(),
                            at: event.at.clone(),
                        },
                    );
                }
            } else if event.kind == "close" {
                open.remove(&event.body);
            }
        }
        let mut items: Vec<_> = open.into_values().collect();
        items.sort_by_key(|item| item.seq.parse::<i64>().unwrap_or_default());
        items
    }

    pub fn memory_block(&self, story: &str, viewers: &[&str], query: &str, budget: usize) -> Result<MemoryBlock> {
        self.memory_block_through(story, viewers, query, budget, i64::MAX)
    }

    pub fn memory_block_through(&self, story: &str, viewers: &[&str], query: &str, budget: usize, through: i64) -> Result<MemoryBlock> {
        self.build_memory_block(story, viewers, viewers, query, budget, through, None, true, false)
    }

    /// 2-Zone 프롬프트용 동적 기억 블록:
    /// - 열려 있는 일·회상은 `viewers` 전체 교집합으로 비밀 격리
    /// - 일기·고정·챕터 요약은 실제 화자(`speakers`) 기준으로 조회해 1:1 탈락 방지
    /// - 이미 `chathistory`에 들어가는 원문 창(`exclude_from_seq` 이상)은 중복 주입하지 않음
    #[allow(clippy::too_many_arguments)]
    pub fn scene_memory_block(
        &self,
        story: &str,
        speakers: &[&str],
        viewers: &[&str],
        query: &str,
        budget: usize,
        through: i64,
        exclude_from_seq: Option<i64>,
    ) -> Result<MemoryBlock> {
        let diary_owners = if speakers.is_empty() { viewers } else { speakers };
        self.build_memory_block(story, diary_owners, viewers, query, budget, through, exclude_from_seq, false, true)
    }

    #[allow(clippy::too_many_arguments)]
    fn build_memory_block(
        &self,
        story: &str,
        diary_owners: &[&str],
        viewers: &[&str],
        query: &str,
        budget: usize,
        through: i64,
        exclude_from_seq: Option<i64>,
        include_recent_raw: bool,
        wrap_reference: bool,
    ) -> Result<MemoryBlock> {
        let all = self.view(story, viewers)?;
        let (events, excluded) = all.split_at(all.partition_point(|event| event.seq <= through));
        let excluded_days = excluded.iter().filter_map(|e| e.at.get(..10)).collect::<std::collections::HashSet<_>>();
        let items = Self::open_items_in(events);
        let current_day = self
            .effective_clock(story, &chrono::Utc::now().to_rfc3339())?
            .at
            .get(..10)
            .unwrap_or_default()
            .to_owned();
        let boundaries = Self::chapters_in(events);
        let current_boundary = boundaries.last().and_then(|chapter| chapter.seq.parse::<i64>().ok()).unwrap_or(0);
        let mut sections = Vec::<(String, UsedMemory)>::new();
        let mut three_layer_used: Vec<UsedMemory> = Vec::new();
        if wrap_reference {
            let group_secret_filter = self.plugin_setting("memory", "group_secret_filter")?.as_deref() == Some("true");
            let three = self.build_three_layer_context(story, diary_owners, viewers, group_secret_filter, exclude_from_seq, budget)?;
            three_layer_used = three.used_items;
            if !three.short_term.is_empty() {
                sections.push((
                    format!(
                        "<short_term_notes status=\"background_context_never_speak_for_persona\">\n{}\n</short_term_notes>",
                        three.short_term
                    ),
                    UsedMemory {
                        id: "short_term".into(),
                        label: "Short-term notes".into(),
                        reason: "short_term".into(),
                    },
                ));
            }
            if !three.ongoing_background.is_empty() {
                sections.push((
                    format!(
                        "<ongoing_background status=\"do_not_rush\">\n{}\n</ongoing_background>",
                        three.ongoing_background
                    ),
                    UsedMemory {
                        id: "world_facts".into(),
                        label: "World tracker".into(),
                        reason: "world_tracker".into(),
                    },
                ));
            }
            if !three.past_events.is_empty() {
                sections.push((
                    format!("<past_events status=\"already_happened\">\n{}\n</past_events>", three.past_events),
                    UsedMemory {
                        id: "episodes".into(),
                        label: "Episodes".into(),
                        reason: "episode".into(),
                    },
                ));
            }
            if !three.character_blocks.is_empty() {
                sections.push((
                    three.character_blocks,
                    UsedMemory {
                        id: "character_memory".into(),
                        label: "Character tracker".into(),
                        reason: "character_tracker".into(),
                    },
                ));
            }
        }
        for item in &items {
            sections.push((
                format!("Open: {}", item.text),
                UsedMemory {
                    id: item.seq.clone(),
                    label: item.id.clone(),
                    reason: "open item".into(),
                },
            ));
        }
        let mut diaries = self.list_diaries_for_view(story, diary_owners)?;
        diaries.retain(|diary| !excluded_days.contains(diary.day.as_str()));
        for diary in &diaries {
            let pinned_by_all = diary_owners.iter().all(|person| {
                self.0
                    .query_row(
                        "SELECT pinned FROM diary_user_state WHERE story=? AND person=? AND story_day=?",
                        params![story, person, diary.day],
                        |row| row.get::<_, bool>(0),
                    )
                    .unwrap_or(false)
            });
            if pinned_by_all {
                sections.push((
                    format!("Pinned diary ({}): {}", diary.day, diary.text),
                    UsedMemory {
                        id: diary.day.clone(),
                        label: diary.day.clone(),
                        reason: "pinned".into(),
                    },
                ));
            }
        }
        if !diary_owners.is_empty() {
            let mut stmt = self
                .0
                .prepare("SELECT entry_id,label FROM diary_pin WHERE story=? AND person=? AND entry_kind='event'")?;
            let pins = stmt
                .query_map(params![story, diary_owners[0]], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (id, label) in pins {
                if diary_owners.iter().skip(1).all(|person| {
                    self.0
                        .query_row(
                            "SELECT 1 FROM diary_pin WHERE story=? AND person=? AND entry_kind='event' AND entry_id=?",
                            params![story, person, id],
                            |_| Ok(()),
                        )
                        .optional()
                        .ok()
                        .flatten()
                        .is_some()
                }) {
                    if let Some(event) = events.iter().find(|event| event.kind != "presence" && event.seq.to_string() == id) {
                        sections.push((
                            format!("Pinned: {}", event.body),
                            UsedMemory {
                                id,
                                label,
                                reason: "pinned".into(),
                            },
                        ));
                    }
                }
            }
        }
        let chapter: Vec<_> = events.iter().filter(|e| e.kind == "message" && e.seq >= current_boundary).collect();
        if include_recent_raw {
            for event in chapter.iter().skip(chapter.len().saturating_sub(10)) {
                sections.push((
                    format!("Recent: {}", event.body),
                    UsedMemory {
                        id: event.seq.to_string(),
                        label: "Current chapter".into(),
                        reason: "current chapter".into(),
                    },
                ));
            }
        }
        let chapter_starts = boundaries.iter().filter_map(|chapter| chapter.seq.parse::<i64>().ok()).collect::<Vec<_>>();
        for (index, start) in chapter_starts.iter().enumerate() {
            if *start >= current_boundary {
                continue;
            }
            let end = chapter_starts.get(index + 1).copied().unwrap_or(current_boundary);
            let source = events
                .iter()
                .filter(|event| event.kind == "message" && event.seq >= *start && event.seq < end && event.at.get(..10) == Some(current_day.as_str()))
                .collect::<Vec<_>>();
            let source_key =
                serde_json::to_string(&source.iter().map(|event| (event.story.as_str(), event.seq, &event.body)).collect::<Vec<_>>()).unwrap_or_default();
            let mut summaries = diary_owners
                .iter()
                .map(|person| self.chapter_summary(story, person, *start, &source_key))
                .collect::<Result<Vec<_>>>()?;
            if let Some(Some(summary)) = summaries.pop() {
                if summaries.iter().all(|other| other.as_deref() == Some(summary.as_str())) {
                    sections.push((
                        format!("Chapter summary: {summary}"),
                        UsedMemory {
                            id: start.to_string(),
                            label: "Chapter summary".into(),
                            reason: "chapter summary".into(),
                        },
                    ));
                }
            }
        }
        let mut recall_query = query.to_owned();
        for item in &items {
            recall_query.push(' ');
            recall_query.push_str(&item.text);
        }
        let refs = viewers;
        for hit in self.recall(story, refs, &recall_query, 8)? {
            let hit_seq = hit.seq.parse::<i64>().ok();
            if hit_seq.is_some_and(|seq| seq > through) {
                continue;
            }
            if let (Some(min_seq), Some(seq)) = (exclude_from_seq, hit_seq) {
                if seq >= min_seq {
                    continue;
                }
            }
            if !include_recent_raw || !chapter.iter().any(|event| event.seq.to_string() == hit.seq && event.story == hit.story) {
                sections.push((
                    format!("Recall ({}): {}", hit.relative_time, hit.body),
                    UsedMemory {
                        id: hit.seq.clone(),
                        label: hit.relative_time,
                        reason: format!("recall hit: {}", recall_query.split_whitespace().take(4).collect::<Vec<_>>().join(" ")),
                    },
                ));
            }
        }
        diaries.retain(|diary| diary.day < current_day);
        diaries.sort_by(|a, b| b.day.cmp(&a.day));
        let daily_days = diaries.iter().take(7).map(|diary| diary.day.clone()).collect::<std::collections::HashSet<_>>();
        let mut bundles = Vec::new();
        if let Some((person, rest)) = diary_owners.split_first() {
            for source in self.diary_bundle_sources(story, person)? {
                if !excluded_days.is_empty()
                    && bundle_days(&source.level, &source.period)
                        .iter()
                        .any(|day| excluded_days.contains(day.as_str()))
                {
                    continue;
                }
                let Some(bundle) = self.diary_bundle(story, person, &source.level, &source.period, &source.source_key)? else {
                    continue;
                };
                if rest.iter().all(|other| {
                    self.diary_bundle_sources(story, other).ok().is_some_and(|sources| {
                        sources.iter().any(|other_source| {
                            other_source.level == source.level && other_source.period == source.period && other_source.source_key == source.source_key
                        }) && self
                            .diary_bundle(story, other, &source.level, &source.period, &source.source_key)
                            .ok()
                            .flatten()
                            .is_some_and(|other_bundle| other_bundle.text == bundle.text)
                    })
                }) {
                    bundles.push((source, bundle.text));
                }
            }
        }
        let covered = bundles
            .iter()
            .flat_map(|(source, _)| bundle_days(&source.level, &source.period))
            .collect::<std::collections::HashSet<_>>();
        for diary in diaries.iter().filter(|diary| !daily_days.contains(&diary.day) && !covered.contains(&diary.day)) {
            sections.push((
                format!("Diary ({}): {}", diary.day, diary.text),
                UsedMemory {
                    id: diary.day.clone(),
                    label: diary.day.clone(),
                    reason: "diary".into(),
                },
            ));
        }
        for (source, text) in bundles {
            sections.push((
                format!("{} bundle ({}): {}", source.level, source.period, text),
                UsedMemory {
                    id: source.period,
                    label: source.level,
                    reason: "diary bundle".into(),
                },
            ));
        }
        let mut latest = diaries.iter().filter(|diary| daily_days.contains(&diary.day)).collect::<Vec<_>>();
        latest.sort_by(|a, b| b.day.cmp(&a.day));
        let insert_at = sections.iter().position(|(_, item)| item.reason == "diary").unwrap_or(sections.len());
        for (offset, diary) in latest.into_iter().enumerate() {
            sections.insert(
                insert_at + offset,
                (
                    format!("Diary ({}): {}", diary.day, diary.text),
                    UsedMemory {
                        id: diary.day.clone(),
                        label: diary.day.clone(),
                        reason: "diary".into(),
                    },
                ),
            );
        }
        let mut kept = Vec::new();
        let mut used = 0usize;
        let mut used_items = Vec::new();
        for (section, used_item) in sections {
            let size = section.chars().count() + usize::from(!kept.is_empty());
            if used.saturating_add(size) > budget {
                break;
            }
            used += size;
            kept.push(section);
            if !matches!(used_item.id.as_str(), "short_term" | "world_facts" | "episodes" | "character_memory") {
                used_items.push(used_item);
            }
        }
        if !three_layer_used.is_empty() {
            let mut combined = three_layer_used;
            combined.extend(used_items);
            used_items = combined;
        }
        let raw_text = kept.join("\n");
        let text = if wrap_reference && !raw_text.is_empty() {
            format!("<story_memory type=\"reference_only\">\n{raw_text}\n</story_memory>")
        } else {
            raw_text
        };
        Ok(MemoryBlock {
            char_count: text.chars().count(),
            text,
            used: used_items,
        })
    }

    pub fn diary_source(&self, story: &str, person: &str, day: &str) -> Result<(String, Vec<Event>)> {
        let events: Vec<_> = self
            .view(story, &[person])?
            .into_iter()
            .filter(|event| event.kind != "presence" && event.at.get(..10) == Some(day))
            .collect();
        let key = serde_json::to_string(
            &events
                .iter()
                .map(|event| {
                    let edits = event.meta["edits"].as_array().map_or(0, Vec::len);
                    match event.meta["chosen"].as_u64().unwrap_or_default() {
                        0 => serde_json::json!([event.story, event.seq, edits]),
                        chosen => serde_json::json!([event.story, event.seq, edits, chosen]),
                    }
                })
                .collect::<Vec<_>>(),
        )
        .unwrap_or_default();
        Ok((key, events))
    }

    pub fn cached_diary(&self, story: &str, person: &str, day: &str, source_key: &str) -> Result<Option<Diary>> {
        if let Some(text) = self
            .0
            .query_row(
                "SELECT override_text FROM diary_user_state WHERE story=? AND person=? AND story_day=? AND override_text IS NOT NULL",
                params![story, person, day],
                |row| row.get::<_, String>(0),
            )
            .optional()?
        {
            return Ok(Some(Diary {
                story: story.into(),
                person: person.into(),
                day: day.into(),
                text,
                source_key: source_key.into(),
                pinned: self.diary_pinned(story, person, day)?,
                edited: true,
            }));
        }
        let cached = self
            .0
            .query_row(
                "SELECT story,person,story_day,text,source_key FROM diary_cache WHERE story=? AND person=? AND story_day=? AND source_key=?",
                params![story, person, day, source_key],
                |row| {
                    Ok(Diary {
                        story: row.get(0)?,
                        person: row.get(1)?,
                        day: row.get(2)?,
                        text: row.get(3)?,
                        source_key: row.get(4)?,
                        pinned: false,
                        edited: false,
                    })
                },
            )
            .optional()?;
        if let Some(mut diary) = cached {
            diary.pinned = self.diary_pinned(story, person, day)?;
            diary.edited = self.diary_edited(story, person, day)?;
            return Ok(Some(diary));
        }
        Ok(self
            .0
            .query_row(
                "SELECT story,person,story_day,text,source_key FROM diary_cache WHERE person=? AND story_day=? AND source_key=? ORDER BY story LIMIT 1",
                params![person, day, source_key],
                |row| {
                    Ok(Diary {
                        story: row.get(0)?,
                        person: row.get(1)?,
                        day: row.get(2)?,
                        text: row.get(3)?,
                        source_key: row.get(4)?,
                        pinned: false,
                        edited: false,
                    })
                },
            )
            .optional()?
            .map(|mut diary| {
                diary.story = story.to_owned();
                diary.pinned = self.diary_pinned(story, person, day).unwrap_or(false);
                diary.edited = self.diary_edited(story, person, day).unwrap_or(false);
                diary
            }))
    }

    fn diary_pinned(&self, story: &str, person: &str, day: &str) -> Result<bool> {
        Ok(self
            .0
            .query_row(
                "SELECT pinned FROM diary_user_state WHERE story=? AND person=? AND story_day=?",
                params![story, person, day],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(false))
    }

    fn diary_edited(&self, story: &str, person: &str, day: &str) -> Result<bool> {
        Ok(self
            .0
            .query_row(
                "SELECT override_text IS NOT NULL FROM diary_user_state WHERE story=? AND person=? AND story_day=?",
                params![story, person, day],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(false))
    }

    pub fn save_diary(&mut self, story: &str, person: &str, day: &str, source_key: &str, text: &str) -> Result<()> {
        self.0.execute("INSERT INTO diary_cache(story,person,story_day,source_key,text) VALUES(?,?,?,?,?) ON CONFLICT(story,person,story_day) DO UPDATE SET source_key=excluded.source_key,text=excluded.text WHERE NOT EXISTS (SELECT 1 FROM diary_user_state u WHERE u.story=excluded.story AND u.person=excluded.person AND u.story_day=excluded.story_day AND u.override_text IS NOT NULL)", params![story,person,day,source_key,text])?;
        Ok(())
    }

    pub fn edit_diary(&mut self, story: &str, person: &str, day: &str, text: &str) -> Result<()> {
        let (source, _) = self.diary_source(story, person, day)?;
        self.0.execute(
            "INSERT INTO diary_user_state(story,person,story_day,override_text,override_source) VALUES(?,?,?,?,?)
            ON CONFLICT(story,person,story_day) DO UPDATE SET override_text=excluded.override_text, override_source=excluded.override_source",
            params![story, person, day, text, source],
        )?;
        Ok(())
    }

    pub fn pin_diary(&mut self, story: &str, person: &str, day: &str, pinned: bool) -> Result<()> {
        self.0.execute("INSERT INTO diary_user_state(story,person,story_day,pinned) VALUES(?,?,?,?) ON CONFLICT(story,person,story_day) DO UPDATE SET pinned=excluded.pinned", params![story,person,day,pinned])?;
        Ok(())
    }

    pub fn diary_bundle(&self, story: &str, person: &str, level: &str, period: &str, source_key: &str) -> Result<Option<DiaryBundle>> {
        Ok(self
            .0
            .query_row(
                "SELECT story,person,level,period,text,source_key FROM diary_bundle_cache WHERE story=? AND person=? AND level=? AND period=? AND source_key=?",
                params![story, person, level, period, source_key],
                |row| {
                    Ok(DiaryBundle {
                        story: row.get(0)?,
                        person: row.get(1)?,
                        level: row.get(2)?,
                        period: row.get(3)?,
                        text: row.get(4)?,
                        source_key: row.get(5)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn save_diary_bundle(&mut self, story: &str, person: &str, level: &str, period: &str, source_key: &str, text: &str) -> Result<()> {
        self.0.execute("INSERT INTO diary_bundle_cache(story,person,level,period,source_key,text) VALUES(?,?,?,?,?,?) ON CONFLICT(story,person,level,period) DO UPDATE SET source_key=excluded.source_key,text=excluded.text", params![story,person,level,period,source_key,text])?;
        Ok(())
    }

    pub fn diary_bundle_sources(&self, story: &str, person: &str) -> Result<Vec<DiaryBundleSource>> {
        use chrono::{Datelike, Duration, NaiveDate, Weekday};
        let Some(today) = self
            .story_clock(story, &chrono::Utc::now().to_rfc3339())?
            .and_then(|at| at.get(..10).map(str::to_owned))
            .and_then(|d| NaiveDate::parse_from_str(&d, "%Y-%m-%d").ok())
        else {
            return Ok(Vec::new());
        };
        let mut diaries = self.diaries_for_ai(story, person)?;
        diaries.sort_by(|a, b| a.day.cmp(&b.day));
        if diaries.len() <= 7 {
            return Ok(Vec::new());
        }
        let diary_days = diaries.iter().map(|diary| diary.day.clone()).collect::<std::collections::HashSet<_>>();
        let required_days = self
            .view(story, &[person])?
            .into_iter()
            .filter(|event| event.kind != "presence")
            .filter_map(|event| event.at.get(..10).map(str::to_owned))
            .collect::<std::collections::HashSet<_>>();
        let daily_start = diaries[diaries.len() - 7].day.clone();
        let Some(daily_start) = NaiveDate::parse_from_str(&daily_start, "%Y-%m-%d").ok() else {
            return Ok(Vec::new());
        };
        let mut weeks = std::collections::BTreeMap::<String, Vec<Diary>>::new();
        for diary in diaries {
            let Ok(date) = NaiveDate::parse_from_str(&diary.day, "%Y-%m-%d") else {
                continue;
            };
            if date >= daily_start {
                continue;
            }
            let week = date.iso_week();
            let period = format!("{:04}-W{:02}", week.year(), week.week());
            let end = date + Duration::days(i64::from(Weekday::Sun.num_days_from_monday()) - i64::from(date.weekday().num_days_from_monday()));
            let start = date - Duration::days(i64::from(date.weekday().num_days_from_monday()));
            let source_complete = required_days.iter().all(|day| {
                NaiveDate::parse_from_str(day, "%Y-%m-%d")
                    .ok()
                    .is_none_or(|event_day| event_day < start || event_day > end || diary_days.contains(day))
            });
            if end < today && end < daily_start && source_complete {
                weeks.entry(period).or_default().push(diary);
            }
        }
        let week_keys = weeks.keys().cloned().collect::<Vec<_>>();
        let old_weeks = if week_keys.len() > 4 {
            week_keys[..week_keys.len() - 4].to_vec()
        } else {
            Vec::new()
        };
        let mut sources = Vec::new();
        for (period, rows) in weeks {
            if old_weeks.contains(&period) && week_month_complete(&period, today) {
                continue;
            }
            sources.push(bundle_source("week", &period, rows));
        }
        let mut months = std::collections::BTreeMap::<String, Vec<Diary>>::new();
        for period in old_weeks {
            let Some(rows) = self.diaries_for_iso_week(story, person, &period)? else {
                continue;
            };
            let Some(date) = NaiveDate::parse_from_str(&format!("{}-1", period), "%G-W%V-%u").ok() else {
                continue;
            };
            let month = date.format("%Y-%m").to_string();
            let month_end = NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d")
                .ok()
                .and_then(|d| d.checked_add_months(chrono::Months::new(1)))
                .and_then(|d| d.pred_opt());
            if month_end.is_some_and(|end| end < today) {
                months.entry(month).or_default().extend(rows);
            }
        }
        for (period, mut rows) in months {
            rows.sort_by(|a, b| a.day.cmp(&b.day));
            sources.push(bundle_source("month", &period, rows));
        }
        Ok(sources)
    }

    fn diaries_for_iso_week(&self, story: &str, person: &str, period: &str) -> Result<Option<Vec<Diary>>> {
        use chrono::Datelike;
        Ok(Some(
            self.diaries_for_ai(story, person)?
                .into_iter()
                .filter(|d| {
                    chrono::NaiveDate::parse_from_str(&d.day, "%Y-%m-%d")
                        .ok()
                        .is_some_and(|date| format!("{:04}-W{:02}", date.iso_week().year(), date.iso_week().week()) == period)
                })
                .collect(),
        ))
    }

    pub fn add_memory_pin(&mut self, story: &str, person: &str, kind: &str, id: &str, label: &str) -> Result<()> {
        self.0.execute("INSERT INTO diary_pin(story,person,entry_kind,entry_id,label) VALUES(?,?,?,?,?) ON CONFLICT(story,person,entry_kind,entry_id) DO UPDATE SET label=excluded.label", params![story,person,kind,id,label])?;
        Ok(())
    }

    pub fn memory_rows(&self, story: &str, ids: &[UsedMemory]) -> Result<Vec<MemoryRow>> {
        let mut rows = Vec::new();
        for item in ids {
            let text = if let Some((table, raw_id)) = item.id.split_once(':') {
                self.lookup_three_layer_text(table, raw_id)?.unwrap_or_default()
            } else {
                match item.reason.as_str() {
                    "diary" => self
                        .0
                        .query_row(
                            "SELECT text FROM diary_cache WHERE story=? AND story_day=? LIMIT 1",
                            params![story, item.id],
                            |r| r.get(0),
                        )
                        .optional()?
                        .unwrap_or_default(),
                    "chapter summary" => self
                        .0
                        .query_row(
                            "SELECT text FROM chapter_summary_cache WHERE story=? AND chapter_seq=? LIMIT 1",
                            params![story, item.id.parse::<i64>().unwrap_or_default()],
                            |r| r.get(0),
                        )
                        .optional()?
                        .unwrap_or_default(),
                    "diary bundle" => self
                        .0
                        .query_row(
                            "SELECT text FROM diary_bundle_cache WHERE story=? AND level=? AND period=? LIMIT 1",
                            params![story, item.label, item.id],
                            |r| r.get(0),
                        )
                        .optional()?
                        .unwrap_or_default(),
                    _ => self
                        .line(story)?
                        .into_iter()
                        .find(|event| !event.deleted && event.meta["hidden"] != true && event.seq.to_string() == item.id)
                        .map(|event| event.body)
                        .unwrap_or_default(),
                }
            };
            rows.push(MemoryRow {
                id: item.id.clone(),
                label: item.label.clone(),
                reason: item.reason.clone(),
                text,
            });
        }
        Ok(rows)
    }

    pub fn list_diaries(&self, story: &str, person: &str) -> Result<Vec<Diary>> {
        let mut stmt = self.0.prepare("WITH RECURSIVE lineage(id) AS (SELECT id FROM story WHERE id=? UNION ALL SELECT s.parent FROM story s JOIN lineage l ON s.id=l.id WHERE s.parent IS NOT NULL) SELECT story_day FROM (SELECT d.story_day FROM diary_cache d JOIN lineage l ON l.id=d.story WHERE d.person=? UNION SELECT u.story_day FROM diary_user_state u JOIN lineage l ON l.id=u.story WHERE u.person=?) ORDER BY story_day")?;
        let days = stmt
            .query_map(params![story, person, person], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut diaries = Vec::new();
        for day in days {
            let (key, _) = self.diary_source(story, person, &day)?;
            if let Some(diary) = self.cached_diary(story, person, &day, &key)? {
                diaries.push(diary);
            }
        }
        Ok(diaries)
    }

    fn diaries_for_ai(&self, story: &str, person: &str) -> Result<Vec<Diary>> {
        let diaries = self.list_diaries(story, person)?;
        let mut available = Vec::with_capacity(diaries.len());
        let mut valid = self.0.prepare(
            "SELECT EXISTS(SELECT 1 FROM diary_user_state u
             WHERE u.story=?1 AND u.person=?2 AND u.story_day=?3 AND u.override_source IS NOT NULL
               AND NOT EXISTS(SELECT value FROM json_each(u.override_source)
                              EXCEPT SELECT value FROM json_each(?4)))",
        )?;
        for diary in diaries {
            if !diary.edited || valid.query_row(params![story, person, diary.day, diary.source_key], |r| r.get::<_, bool>(0))? {
                available.push(diary);
            }
        }
        Ok(available)
    }

    fn list_diaries_for_view(&self, story: &str, viewers: &[&str]) -> Result<Vec<Diary>> {
        let Some((first, rest)) = viewers.split_first() else {
            return Ok(Vec::new());
        };
        let mut common = self.diaries_for_ai(story, first)?;
        for viewer in rest {
            let theirs = self.diaries_for_ai(story, viewer)?;
            common.retain(|diary| {
                theirs
                    .iter()
                    .any(|other| other.day == diary.day && other.text == diary.text && other.source_key == diary.source_key)
            });
        }
        Ok(common)
    }
}

fn bundle_source(level: &str, period: &str, rows: Vec<Diary>) -> DiaryBundleSource {
    let serialized = rows
        .iter()
        .map(|diary| (&diary.day, &diary.source_key, &diary.text, diary.edited))
        .collect::<Vec<_>>();
    let source_key = serde_json::to_string(&serialized).unwrap_or_default();
    let prompt_text = rows
        .iter()
        .map(|diary| format!("[{}] {}", diary.day, diary.text))
        .collect::<Vec<_>>()
        .join("\n");
    DiaryBundleSource {
        level: level.into(),
        period: period.into(),
        source_key,
        prompt_text,
    }
}

fn bundle_days(level: &str, period: &str) -> Vec<String> {
    use chrono::{Duration, NaiveDate};
    let start = if level == "week" {
        NaiveDate::parse_from_str(&format!("{}-1", period), "%G-W%V-%u").ok()
    } else {
        NaiveDate::parse_from_str(&format!("{period}-01"), "%Y-%m-%d").ok()
    };
    let Some(start) = start else { return Vec::new() };
    let end = if level == "week" {
        start + Duration::days(6)
    } else {
        start
            .checked_add_months(chrono::Months::new(1))
            .and_then(|date| date.pred_opt())
            .unwrap_or(start)
    };
    let mut days = Vec::new();
    let mut date = start;
    while date <= end {
        days.push(date.format("%Y-%m-%d").to_string());
        date += Duration::days(1);
    }
    days
}

fn week_month_complete(period: &str, today: chrono::NaiveDate) -> bool {
    use chrono::NaiveDate;
    NaiveDate::parse_from_str(&format!("{period}-1"), "%G-W%V-%u")
        .ok()
        .and_then(|start| NaiveDate::parse_from_str(&format!("{}-01", start.format("%Y-%m")), "%Y-%m-%d").ok())
        .and_then(|first| first.checked_add_months(chrono::Months::new(1)))
        .and_then(|next| next.pred_opt())
        .is_some_and(|end| end < today)
}

fn fts_query(query: &str) -> (Option<String>, Vec<String>) {
    let terms = query
        .split_whitespace()
        .filter(|s| s.chars().any(char::is_alphanumeric))
        .map(|s| s.trim_matches(|c: char| !c.is_alphanumeric()).to_owned())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let long = terms
        .iter()
        .filter(|s| s.chars().count() >= 3)
        .map(|s| format!("\"{}\"", s.replace('"', "")))
        .collect::<Vec<_>>();
    let short = terms.into_iter().filter(|s| s.chars().count() < 3).take(8).collect();
    ((!long.is_empty()).then(|| long.join(" OR ")), short)
}

fn relative_days(days: i64) -> String {
    match days {
        0 => "today".into(),
        1 => "1 day ago".into(),
        n => format!("{n} days ago"),
    }
}

#[cfg(test)]
mod tests {
    use crate::{fixture::store, NewEvent, Result};

    #[test]
    fn korean_recall_supports_short_and_inflected_terms_without_leaking_viewers() -> Result<()> {
        let mut db = store()?;
        db.append(
            "root",
            NewEvent::new("2026-12-01T12:00:00Z", "scene", "message", "민지 선물로 빨간 목도리를 사자", &["a"]),
        )?;
        assert_eq!(db.recall("root", &["a"], "선물", 10)?.len(), 1);
        assert_eq!(db.recall("root", &["a"], "목도리", 10)?.len(), 1);
        assert!(db.recall("root", &["b"], "선물", 10)?.is_empty());
        db.append(
            "root",
            NewEvent::new("2026-12-01T12:00:00Z", "scene", "message", "Let's buy a red scarf as a gift", &["a"]),
        )?;
        assert_eq!(db.recall("root", &["a"], "scarf", 10)?.len(), 1);
        Ok(())
    }

    #[test]
    fn chapter_boundaries_are_events_and_current_window_keeps_at_least_ten_lines() -> Result<()> {
        let mut db = store()?;
        for i in 1..=20 {
            db.append(
                "root",
                NewEvent::new("2026-12-01T12:00:00Z", "scene", "message", &format!("line {i}"), &["a", "b"]),
            )?;
        }
        db.split_chapter("root", 3, "First", &["a", "b"], "2026-12-01T12:00:00Z")?;
        db.split_chapter("root", 8, "Second", &["a", "b"], "2026-12-01T12:00:00Z")?;
        assert_eq!(db.chapters("root", &["a"])?.len(), 2);
        db.rename_chapter("root", 3, "Renamed", &["a", "b"], "2026-12-01T12:00:00Z")?;
        assert_eq!(db.chapters("root", &["a"])?[0].title, "Renamed");
        let source = db.view("root", &["a"])?;
        let first = source
            .iter()
            .filter(|event| event.kind == "message" && event.seq >= 3 && event.seq < 8)
            .collect::<Vec<_>>();
        let source_key = serde_json::to_string(&first.iter().map(|event| (event.story.as_str(), event.seq, &event.body)).collect::<Vec<_>>()).unwrap();
        db.save_chapter_summary("root", "a", 3, &source_key, "Closed chapter recap")?;
        let block = db.memory_block("root", &["a"], "", 5000)?;
        for n in 11..=20 {
            assert!(block.text.contains(&format!("line {n}")));
        }
        assert!(!block.text.contains("line 7"));
        assert!(block.text.contains("Closed chapter recap"));
        assert!(!block.text.contains("line 3"));
        Ok(())
    }

    #[test]
    fn chapter_summary_cache_reuses_only_matching_source_keys() -> Result<()> {
        let mut db = store()?;
        db.append("root", NewEvent::new("2026-12-01T12:00:00Z", "scene", "message", "chapter source", &["a"]))?;
        db.save_chapter_summary("root", "a", 1, "source-v1", "English summary with quote [event seq: 1]")?;
        assert_eq!(
            db.chapter_summary("root", "a", 1, "source-v1")?.as_deref(),
            Some("English summary with quote [event seq: 1]")
        );
        assert!(db.chapter_summary("root", "a", 1, "source-v2")?.is_none());
        Ok(())
    }

    #[test]
    fn changing_a_source_keeps_user_edits_but_stops_sending_them() -> Result<()> {
        let mut db = store()?;
        let seq = db.append("root", crate::fixture::message("confidential", &["a"]))?;
        let day = "2026-12-01";
        db.edit_diary("root", "a", day, "personal summary")?;
        db.pin_diary("root", "a", day, true)?;
        assert!(db.memory_block("root", &["a"], "", 1000)?.text.contains("personal summary"));
        db.set_message_hidden("root", seq, true)?;
        assert_eq!(db.list_diaries("root", "a")?[0].text, "personal summary");
        assert!(db.memory_block("root", &["a"], "", 1000)?.text.is_empty());
        db.set_message_hidden("root", seq, false)?;
        assert!(db.memory_block("root", &["a"], "", 1000)?.text.contains("personal summary"));
        db.delete("root", seq)?;
        assert!(db.memory_block("root", &["a"], "", 1000)?.text.is_empty());
        Ok(())
    }

    #[test]
    fn diary_override_survives_source_regeneration_and_pin_is_in_memory_first() -> Result<()> {
        let mut db = store()?;
        db.append("root", crate::NewEvent::new("2026-12-01T12:00:00Z", "scene", "message", "day one", &["a"]))?;
        let (source, _) = db.diary_source("root", "a", "2026-12-01")?;
        db.save_diary("root", "a", "2026-12-01", &source, "generated")?;
        db.edit_diary("root", "a", "2026-12-01", "my version")?;
        db.pin_diary("root", "a", "2026-12-01", true)?;
        let listed = db.list_diaries("root", "a")?;
        assert!(listed[0].pinned);
        assert!(listed[0].edited);
        db.append("root", crate::NewEvent::new("2026-12-02T12:00:00Z", "scene", "message", "new day", &["a"]))?;
        let changed = db.diary_source("root", "a", "2026-12-01")?.0;
        db.save_diary("root", "a", "2026-12-01", &changed, "regenerated")?;
        assert_eq!(db.list_diaries("root", "a")?[0].text, "my version");
        let block = db.memory_block("root", &["a"], "", 1000)?;
        assert!(block.text.starts_with("Pinned diary (2026-12-01): my version"));
        assert_eq!(block.used[0].reason, "pinned");
        Ok(())
    }

    #[test]
    fn diary_bundle_source_tracks_user_overrides() -> Result<()> {
        let mut db = store()?;
        for offset in 0..15 {
            let day = (chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap() + chrono::Days::new(offset))
                .format("%Y-%m-%d")
                .to_string();
            db.append("root", NewEvent::new(&format!("{day}T12:00:00Z"), "scene", "message", "source", &["a"]))?;
            db.next_day("root", &format!("{day}T12:00:00Z"), &["a"])?;
        }
        for offset in 0..15 {
            let day = (chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap() + chrono::Days::new(offset))
                .format("%Y-%m-%d")
                .to_string();
            let (key, _) = db.diary_source("root", "a", &day)?;
            db.save_diary("root", "a", &day, &key, &format!("generated {offset}"))?;
        }
        let before = db.diary_bundle_sources("root", "a")?.into_iter().find(|source| source.level == "week").unwrap();
        assert!(before.prompt_text.contains("generated 0"));
        db.edit_diary("root", "a", "2026-12-01", "user override")?;
        let after = db.diary_bundle_sources("root", "a")?.into_iter().find(|source| source.level == "week").unwrap();
        assert_ne!(before.source_key, after.source_key);
        assert!(after.prompt_text.contains("user override"));
        db.save_diary_bundle("root", "a", "week", &before.period, &before.source_key, "old bundle")?;
        assert!(db.diary_bundle("root", "a", "week", &before.period, &after.source_key)?.is_none());
        Ok(())
    }

    #[test]
    fn memory_used_records_only_ids_and_short_labels() -> Result<()> {
        let mut db = store()?;
        db.append(
            "root",
            crate::NewEvent::new("2026-11-01T12:00:00Z", "scene", "message", "red scarf plan", &["a"]),
        )?;
        db.append("root", crate::NewEvent::new("2026-12-01T12:00:00Z", "scene", "message", "today", &["a"]))?;
        db.split_chapter("root", 2, "Current", &["a"], "2026-12-01T12:00:00Z")?;
        let block = db.memory_block("root", &["a"], "scarf", 1000)?;
        assert!(block.used.iter().any(|item| item.reason.starts_with("recall hit")));
        assert!(block.used.iter().all(|item| !item.label.contains("red scarf plan")));
        Ok(())
    }
}
