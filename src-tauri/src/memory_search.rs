//! Memories are kept in English, whatever language is spoken. A small model the person chose
//! turns what was just said into English words to look for. Without it, or when it is late or
//! fails, the talk itself is looked for as it is.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{LazyLock, Mutex},
    time::Duration,
};
use tokio::sync::{watch, Semaphore};

use crate::{generation::utility_prompts, media, story_store::StoryStore};

const WAIT: Duration = Duration::from_secs(3);
const HARD_LIMIT: Duration = Duration::from_secs(15);
const MOST_WORDS: usize = 20;
const LONGEST_WORD: usize = 40;
/// What these are kept as among the translations.
const LANGUAGE: &str = "words to find memories";
type FlightMap = HashMap<(PathBuf, String), watch::Receiver<Option<Option<String>>>>;
static CALLS: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(4));
static IN_FLIGHT: LazyLock<Mutex<FlightMap>> = LazyLock::new(Default::default);

struct FlightGuard {
    flight: (PathBuf, String),
    tx: watch::Sender<Option<Option<String>>>,
}
impl Drop for FlightGuard {
    fn drop(&mut self) {
        let _ = IN_FLIGHT.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.flight);
        self.tx.send_if_modified(|slot| {
            if slot.is_none() {
                *slot = Some(None);
                true
            } else {
                false
            }
        });
    }
}

/// Pays at most once for the same talk. A late answer is kept for the next time.
/// Nothing is paid once who may see what changed since `fence`.
pub(crate) async fn words(store: &StoryStore, story: &str, talk: String, may_call: bool, fence: story_core::VisibilityFence) -> Option<String> {
    let choice = store.settings.get().memory_model?;
    let system = utility_prompts(store, Some(story.to_owned())).await.ok()?.memory_query;
    let key = media::sha(&[&choice.profile_id, &choice.model, &system, &talk]);
    if let Ok(Some(known)) = media::cached(store, &key, LANGUAGE).await {
        return Some(known);
    }
    if !may_call {
        return None;
    }
    let flight = (store.data_dir.clone(), key.clone());
    let mut rx = {
        let mut map = IN_FLIGHT.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = map.get(&flight) {
            existing.clone()
        } else {
            let (tx, rx) = watch::channel(None);
            map.insert(flight.clone(), rx.clone());
            let store = store.clone();
            let story = story.to_owned();
            tokio::spawn(async move {
                let guard = FlightGuard { flight, tx };
                let result = async {
                    let mut chosen = media::choose_unasked(&store, choice).await?;
                    chosen.guard = store.db.execute_read(move |tx| media::Guard::pinned(tx, fence, Some(&story))).await?;
                    let words = listed(&media::write_text_with(&store, &chosen, system, talk, &CALLS, Some(HARD_LIMIT)).await?);
                    media::keep(&store, key, LANGUAGE, words.clone()).await?;
                    story_core::Result::Ok(words)
                }
                .await
                .ok();
                let _ = guard.tx.send(Some(result));
            });
            rx
        }
    };
    tokio::time::timeout(WAIT, async move {
        loop {
            if let Some(done) = rx.borrow_and_update().clone() {
                return done;
            }
            if rx.changed().await.is_err() {
                return None;
            }
        }
    })
    .await
    .ok()?
}

fn listed(answer: &str) -> String {
    let words = answer
        .split([',', '\n', ';'])
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| !w.is_empty() && w.chars().count() <= LONGEST_WORD);
    words.take(MOST_WORDS).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_becomes_a_short_list() {
        assert_eq!(listed("- rain\n- \"umbrella\", 유나;\n\n"), "rain, umbrella, 유나");
        assert_eq!(listed(&"word,".repeat(50)).split(", ").count(), MOST_WORDS);
        assert_eq!(listed(&"long ".repeat(50)), "");
    }
}
