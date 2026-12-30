//! Asks a model once how some entries could be staged, with nothing but the pictures the story
//! has. What it says is only a proposal: the page keeps what fits, and the story stays as written.

use crate::{game::StoryGameMeta, ipc::*, media, story_store::StoryStore};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;
use story_core::{self as s, StoryCoreError::Domain};

const MAX_ENTRIES: usize = 12;
const MAX_CHARS: usize = 40_000;
const MAX_MISSING: usize = 20;
const MAX_MISSING_CHARS: usize = 120;

struct Actor {
    id: String,
    name: String,
    looks: Vec<String>,
}
/// Who and what may be put on the stage.
struct Props {
    actors: Vec<Actor>,
    backgrounds: Vec<String>,
}
impl Props {
    fn of(tx: &s::StoryTransaction<'_>, story: &str) -> s::Result<Self> {
        let game = StoryGameMeta::of(&s::story(tx, story)?.meta_json).unwrap_or_default();
        let mut actors = vec![];
        for member in s::list_cast(tx, story)?.into_iter().filter(|c| c.kind != "persona") {
            let meta: Value = serde_json::from_str(&s::person(tx, &member.person_id)?.meta_json).unwrap_or_default();
            let named = meta["assets"]["expressions"].as_object().into_iter().flat_map(|all| all.keys().cloned());
            let clips = meta["gameStage"]["mediaClips"].as_array().into_iter().flatten();
            let looks: BTreeSet<_> = named.chain(clips.filter_map(|c| c["label"].as_str().map(Into::into))).collect();
            actors.push(Actor {
                id: member.person_id,
                name: member.name,
                looks: looks.into_iter().collect(),
            });
        }
        Ok(Self {
            actors,
            backgrounds: game.backgrounds.into_keys().collect(),
        })
    }
    fn tell(&self, prompt: &str) -> String {
        let people = self.actors.iter().map(|a| format!("- {}: {}", a.name, a.looks.join(", ")));
        let places = self.backgrounds.iter().map(|b| format!("- {b}"));
        let list = |lines: Vec<String>| if lines.is_empty() { "(none)".into() } else { lines.join("\n") };
        prompt
            .replace("{{people}}", &list(people.collect()))
            .replace("{{backgrounds}}", &list(places.collect()))
    }
}

#[derive(Deserialize)]
struct Told {
    #[serde(default)]
    entries: Vec<ToldEntry>,
    #[serde(default)]
    missing: Vec<String>,
}
#[derive(Deserialize)]
struct ToldEntry {
    id: Value,
    #[serde(default)]
    cues: Vec<ToldCue>,
}
#[derive(Deserialize)]
struct ToldCue {
    line: u32,
    #[serde(default)]
    background: Option<String>,
    #[serde(default)]
    people: Option<Vec<ToldPerson>>,
    #[serde(default)]
    transition: Option<String>,
}
#[derive(Deserialize)]
struct ToldPerson {
    name: String,
    #[serde(default)]
    expression: String,
    #[serde(default)]
    position: String,
}

/// Keeps what names an entry, a line, and pictures that exist. One wrong name never costs the rest.
fn directions(raw: &str, asked: &[StageEntryV1], props: &Props) -> Option<StageDirectResultV1> {
    let json = raw.get(raw.find('{')?..=raw.rfind('}')?)?;
    let told: Told = serde_json::from_str(json).ok()?;
    let same = |a: &str, b: &str| a.trim().to_lowercase() == b.trim().to_lowercase();
    let mut entries = vec![];
    for entry in told.entries {
        let id = entry.id.as_str().map_or_else(|| entry.id.to_string(), Into::into);
        let Some(source) = asked.iter().find(|e| e.seq == id.trim_start_matches('#')) else {
            continue;
        };
        let mut cues: Vec<_> = entry
            .cues
            .into_iter()
            .filter(|cue| (cue.line as usize) < source.lines.len())
            .filter_map(|cue| {
                let background = cue.background.and_then(|b| props.backgrounds.iter().find(|x| same(x, &b)).cloned());
                let people = cue.people.map(|all| {
                    let known = all.into_iter().filter_map(|p| {
                        let actor = props.actors.iter().find(|a| same(&a.name, &p.name))?;
                        Some(StageDirectPersonV1 {
                            person_id: actor.id.clone(),
                            name: actor.name.clone(),
                            expression: actor.looks.iter().find(|x| same(x, &p.expression)).cloned().unwrap_or_default(),
                            position: Some(p.position)
                                .filter(|at| ["left", "center", "right"].contains(&at.as_str()))
                                .unwrap_or_else(|| "center".into()),
                        })
                    });
                    known.collect::<Vec<_>>()
                });
                (background.is_some() || people.is_some()).then_some(StageDirectCueV1 {
                    line: cue.line,
                    background,
                    people,
                    cut: cue.transition.as_deref() == Some("cut"),
                })
            })
            .collect();
        cues.sort_by_key(|cue| cue.line);
        cues.dedup_by_key(|cue| cue.line);
        entries.push(StageDirectEntryV1 { seq: source.seq.clone(), cues });
    }
    let missing = told.missing.into_iter().map(|m| m.trim().chars().take(MAX_MISSING_CHARS).collect::<String>());
    Some(StageDirectResultV1 {
        entries,
        missing: missing.filter(|m| !m.is_empty()).take(MAX_MISSING).collect(),
    })
}

/// One call for all the entries given. Asked for by a press, so it needs no switch.
pub async fn direct(store: &StoryStore, input: StageDirectInputV1) -> s::Result<StageDirectResultV1> {
    if !store.settings.get().game_enabled {
        return Err(Domain("GAME_DISABLED"));
    }
    let chars: usize = input.entries.iter().flat_map(|e| &e.lines).map(|l| l.chars().count()).sum();
    if input.entries.is_empty() || input.entries.len() > MAX_ENTRIES || chars == 0 || chars > MAX_CHARS {
        return Err(s::INVALID);
    }
    let fence = fence(input.expected_visibility_epoch, input.expected_restore_generation).map_err(|_| s::INVALID)?;
    let mut chosen = media::asked(store, input.profile_id, input.model_override).await?;
    let (story, asked) = (input.story_id.clone(), input.entries.clone());
    let (props, guard) = store
        .db
        .execute_read(move |tx| {
            for entry in &asked {
                let e = s::authorize_event_access(tx, &story, entry.seq.parse().map_err(|_| s::INVALID)?)?;
                if e.channel != "scene" || e.deleted || e.purged {
                    return Err(s::EVENT_NOT_FOUND);
                }
            }
            Ok((Props::of(tx, &story)?, media::Guard::pinned(tx, fence, Some(&story))?))
        })
        .await?;
    chosen.guard = guard;
    let prompt = crate::generation::utility_prompts(store, Some(input.story_id)).await?.stage_direction;
    let told = input.entries.iter().map(|e| {
        let lines = e.lines.iter().enumerate().map(|(i, line)| format!("{i}: {}", line.replace('\n', " ")));
        format!("#{}\n{}", e.seq, lines.collect::<Vec<_>>().join("\n"))
    });
    let text = told.collect::<Vec<_>>().join("\n\n");
    let raw = media::write_text(store, &chosen, props.tell(&prompt), text).await?;
    directions(&raw, &input.entries, &props).ok_or(Domain("STAGE_UNREADABLE"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_story_has_reaches_the_stage() {
        let props = Props {
            actors: vec![Actor {
                id: "y".into(),
                name: "유나".into(),
                looks: vec!["joy".into(), "sad".into()],
            }],
            backgrounds: vec!["카페".into()],
        };
        let asked = [StageEntryV1 {
            seq: "7".into(),
            lines: vec!["하나".into(), "둘".into()],
        }];
        let raw = r##"Sure: {"entries":[
            {"id":"#7","cues":[
                {"line":1,"people":[{"name":"유나","expression":"JOY","position":"left"},{"name":"모르는 사람","expression":"joy"}],"transition":"cut"},
                {"line":0,"background":"카페","people":[{"name":"유나","expression":"angry","position":"behind"}]},
                {"line":1,"background":"바다"},
                {"line":9,"background":"카페"}]},
            {"id":99,"cues":[{"line":0,"background":"카페"}]}
        ],"missing":["밤바다 배경",""]}"##;
        let made = directions(raw, &asked, &props).unwrap();
        assert_eq!(made.missing, ["밤바다 배경"]);
        assert_eq!(made.entries.len(), 1);
        let [first, second] = made.entries[0].cues.as_slice() else {
            panic!("{made:?}")
        };
        assert_eq!((first.line, first.background.as_deref(), first.cut), (0, Some("카페"), false));
        let one = &first.people.as_ref().unwrap()[0];
        assert_eq!((one.expression.as_str(), one.position.as_str()), ("", "center"));
        let two = &second.people.as_ref().unwrap();
        assert_eq!(
            (two.len(), two[0].expression.as_str(), two[0].position.as_str(), second.cut),
            (1, "joy", "left", true)
        );
        assert!(directions("no json here", &asked, &props).is_none());
        let told = props.tell("{{people}}|{{backgrounds}}");
        assert_eq!(told, "- 유나: joy, sad|- 카페");
    }
}
