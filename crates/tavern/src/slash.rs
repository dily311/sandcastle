//! Deterministic slash command tokenizer, parser, and command catalog.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlashCommandSpec {
    pub name: String,
    pub aliases: Vec<String>,
    pub usage: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSlashCommand {
    pub name: String,
    pub args: Vec<String>,
    pub flags: BTreeMap<String, String>,
    pub raw_rest: String,
}

pub fn slash_command_catalog() -> Vec<SlashCommandSpec> {
    vec![
        SlashCommandSpec {
            name: "help".into(),
            aliases: vec!["?".into()],
            usage: "/help [command]".into(),
            description: "List available slash commands or inspect one command".into(),
        },
        SlashCommandSpec {
            name: "send".into(),
            aliases: vec![],
            usage: "/send <text>".into(),
            description: "Append a user message without triggering AI generation".into(),
        },
        SlashCommandSpec {
            name: "sys".into(),
            aliases: vec!["narrator".into()],
            usage: "/sys <text>".into(),
            description: "Append a narrator/system event to the current channel".into(),
        },
        SlashCommandSpec {
            name: "note".into(),
            aliases: vec!["remember".into()],
            usage: "/note [--kind=intent|goal|rule|fact] [--key=<key>] [--pin] <text>".into(),
            description: "Upsert a short-term memory note anchored to the current story".into(),
        },
        SlashCommandSpec {
            name: "clock".into(),
            aliases: vec!["time".into()],
            usage: "/clock <+2h | +30m | +1d | pause | resume | YYYY-MM-DD HH:MM>".into(),
            description: "Advance, set, pause, or resume the story clock".into(),
        },
        SlashCommandSpec {
            name: "chapter".into(),
            aliases: vec!["ch".into()],
            usage: "/chapter <title> | /chapter auto".into(),
            description: "Insert a persisted chapter split or run idempotent auto-splitting".into(),
        },
        SlashCommandSpec {
            name: "fork".into(),
            aliases: vec!["branch".into()],
            usage: "/fork <title> [--seq=<seq>]".into(),
            description: "Create a zero-copy CoW story branch from the current tip or seq".into(),
        },
        SlashCommandSpec {
            name: "cast".into(),
            aliases: vec![],
            usage: "/cast list | /cast add <person_id> | /cast remove <person_id>".into(),
            description: "Inspect or modify the story's authorized cast".into(),
        },
        SlashCommandSpec {
            name: "handoff".into(),
            aliases: vec![],
            usage: "/handoff <from_channel> [--place=<place>] [--confirm]".into(),
            description: "Preview or confirm a phone-to-scene handoff bridge".into(),
        },
        SlashCommandSpec {
            name: "swipe".into(),
            aliases: vec![],
            usage: "/swipe <index> [--seq=<seq>]".into(),
            description: "Switch the active swipe on the latest (or given) event".into(),
        },
        SlashCommandSpec {
            name: "search".into(),
            aliases: vec!["find".into()],
            usage: "/search <query> [--global]".into(),
            description: "Search messages in the current story or across all stories".into(),
        },
        SlashCommandSpec {
            name: "regen".into(),
            aliases: vec!["regenerate".into()],
            usage: "/regen [--seq=<seq>]".into(),
            description: "Generate a new alternative swipe on the target assistant event".into(),
        },
        SlashCommandSpec {
            name: "continue".into(),
            aliases: vec!["cont".into()],
            usage: "/continue [--seq=<seq>]".into(),
            description: "Continue writing from the end of the target assistant event".into(),
        },
        SlashCommandSpec {
            name: "ghost".into(),
            aliases: vec!["ghostwrite".into(), "impersonate".into()],
            usage: "/ghost [hint...]".into(),
            description: "Generate a user-side reply draft without committing an event".into(),
        },
        SlashCommandSpec {
            name: "gen".into(),
            aliases: vec![],
            usage: "/gen <prompt>".into(),
            description: "Run a utility generation with story context without committing an event"
                .into(),
        },
        SlashCommandSpec {
            name: "genraw".into(),
            aliases: vec![],
            usage: "/genraw <prompt>".into(),
            description: "Run a raw prompt generation without story history or committing an event"
                .into(),
        },
    ]
}

fn canonical_name(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    for spec in slash_command_catalog() {
        if spec.name == lower || spec.aliases.iter().any(|a| a == &lower) {
            return spec.name;
        }
    }
    lower
}

/// Parses a slash command string starting with `/`. Returns `None` if `input` does
/// not start with `/`. Supports single/double quoted arguments, `--key=value` / `--flag`
/// options, and preserves `raw_rest` for free-text commands like `/sys` and `/gen`.
pub fn parse_slash_command(input: &str) -> Option<ParsedSlashCommand> {
    let trimmed = input.trim();
    let without_slash = trimmed.strip_prefix('/')?;
    if without_slash.is_empty() {
        return None;
    }
    let split_idx = without_slash
        .find(char::is_whitespace)
        .unwrap_or(without_slash.len());
    let raw_cmd = &without_slash[..split_idx];
    if raw_cmd.is_empty() {
        return None;
    }
    let rest = without_slash[split_idx..].trim();

    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for ch in rest.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' && quote.is_some() {
            escaped = true;
            continue;
        }
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                cur.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch.is_whitespace() {
            if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }

    let mut args = Vec::new();
    let mut flags = BTreeMap::new();
    for tok in tokens {
        if let Some(flag_body) = tok.strip_prefix("--") {
            if let Some((k, v)) = flag_body.split_once('=') {
                if !k.is_empty() {
                    flags.insert(k.to_ascii_lowercase(), v.to_owned());
                    continue;
                }
            } else if !flag_body.is_empty() {
                flags.insert(flag_body.to_ascii_lowercase(), "true".to_owned());
                continue;
            }
        }
        args.push(tok);
    }

    Some(ParsedSlashCommand {
        name: canonical_name(raw_cmd),
        args,
        flags,
        raw_rest: rest.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_aliases_quotes_and_flags() {
        assert!(parse_slash_command("hello world").is_none());
        let cmd = parse_slash_command("/remember --kind=rule --pin \"Never open the north gate\"")
            .unwrap();
        assert_eq!(cmd.name, "note");
        assert_eq!(cmd.flags.get("kind").map(String::as_str), Some("rule"));
        assert_eq!(cmd.flags.get("pin").map(String::as_str), Some("true"));
        assert_eq!(cmd.args, vec!["Never open the north gate"]);

        let ghost = parse_slash_command("/impersonate softly reassure Yuna").unwrap();
        assert_eq!(ghost.name, "ghost");
        assert_eq!(ghost.raw_rest, "softly reassure Yuna");
    }
}
