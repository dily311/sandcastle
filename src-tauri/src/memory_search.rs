//! Memories are kept in English, whatever language is spoken. A small model the person chose
//! turns what was just said into English words to look for. Without it, or when it is late or
//! fails, the talk itself is looked for as it is.

use std::time::Duration;

use crate::{generation::utility_prompts, media, story_store::StoryStore};

const WAIT: Duration = Duration::from_secs(3);
const MOST_WORDS: usize = 20;
const LONGEST_WORD: usize = 40;
/// What these are kept as among the translations.
const LANGUAGE: &str = "words to find memories";

/// Pays at most once for the same talk. A late answer is kept for the next time.
pub(crate) async fn words(store: &StoryStore, story: &str, talk: String, may_call: bool) -> Option<String> {
    let choice = store.settings.get().memory_model?;
    let system = utility_prompts(store, Some(story.to_owned())).await.ok()?.memory_query;
    let key = media::sha(&[&choice.profile_id, &choice.model, &system, &talk]);
    if let Ok(Some(known)) = media::cached(store, &key, LANGUAGE).await {
        return Some(known);
    }
    if !may_call {
        return None;
    }
    let store = store.clone();
    let asked = tokio::spawn(async move {
        let chosen = media::choose_unasked(&store, choice).await?;
        let words = listed(&media::write_text(&store, &chosen, system, talk).await?);
        media::keep(&store, key, LANGUAGE, words.clone()).await?;
        story_core::Result::Ok(words)
    });
    tokio::time::timeout(WAIT, asked).await.ok()?.ok()?.ok()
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
