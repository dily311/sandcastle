use std::sync::LazyLock;

use super::{MacroMode, RegexFields, RegexPlacement, RegexScope, RegexScript, RegexTarget};
use fancy_regex::{Regex, RegexBuilder};

struct Rule {
    regex: Regex,
    global: bool,
    fields: RegexFields,
}

#[derive(Default)]
pub struct Processor {
    rules: Vec<Rule>,
    character: String,
    user: String,
}

fn pattern(text: &str) -> (&str, &str) {
    text.strip_prefix('/')
        .and_then(|v| v.rsplit_once('/'))
        .filter(|(p, flags)| !p.is_empty() && flags.chars().all(|c| "gimsuyd".contains(c)))
        .unwrap_or((text, ""))
}

fn compile(f: &RegexFields, processor: &Processor) -> Option<(Regex, bool)> {
    let (source, flags) = pattern(&f.find_regex);
    let source = match f.substitute_macros {
        MacroMode::None => source.to_owned(),
        mode => processor.names(source, mode == MacroMode::Escaped),
    };
    if source.is_empty() {
        return None;
    }
    let regex = RegexBuilder::new(&source)
        .case_insensitive(flags.contains('i'))
        .multi_line(flags.contains('m'))
        .dot_matches_new_line(flags.contains('s'))
        .build()
        .ok()?;
    Some((regex, flags.contains('g')))
}

pub(super) fn valid(f: &RegexFields) -> bool {
    compile(
        f,
        &Processor {
            character: "Char".into(),
            user: "User".into(),
            rules: vec![],
        },
    )
    .is_some()
}

impl Processor {
    pub fn new(scripts: &[RegexScript], preset: Option<&tavern::Preset>, story: &str, speakers: &[String], character: &str, user: &str) -> Self {
        let mut processor = Self {
            rules: Vec::new(),
            character: character.into(),
            user: user.into(),
        };
        let mut ordered: Vec<_> = scripts
            .iter()
            .filter_map(|s| {
                let f = &s.fields;
                let rank = match f.scope {
                    RegexScope::Global => 0,
                    RegexScope::Character if f.scope_id.as_ref().is_some_and(|id| speakers.contains(id)) => 2,
                    RegexScope::Story if f.scope_id.as_deref() == Some(story) => 3,
                    _ => return None,
                };
                Some((rank, f.clone()))
            })
            .collect();
        if let Some(p) = preset {
            ordered.extend(p.regex.iter().cloned().map(|s| (1, RegexFields::imported(s, None))));
        }
        ordered.sort_by_key(|(rank, f)| (*rank, f.sort_order));
        for (_, mut fields) in ordered.into_iter().filter(|(_, f)| f.enabled && f.target != RegexTarget::Display) {
            if let Some((regex, global)) = compile(&fields, &processor) {
                for trim in &mut fields.trim_strings {
                    *trim = processor.names(trim, false);
                }
                processor.rules.push(Rule { regex, global, fields });
            }
        }
        processor
    }

    fn names(&self, text: &str, escape: bool) -> String {
        static NAMES: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?i)\{\{\s*(char|user)\s*\}\}").unwrap());
        NAMES
            .replace_all(text, |m: &regex::Captures<'_>| {
                let name = if m[1].eq_ignore_ascii_case("char") { &self.character } else { &self.user };
                if escape {
                    regex::escape(name)
                } else {
                    name.clone()
                }
            })
            .into_owned()
    }

    pub fn history(&self, text: &str, placement: RegexPlacement, depth: usize) -> String {
        self.apply(text, placement, Some(depth as i32), |f| f.target == RegexTarget::Prompt)
    }

    pub fn stored(&self, text: &str, placement: RegexPlacement, edit: bool) -> String {
        self.apply(text, placement, Some(0), |f| f.target == RegexTarget::Stored && (!edit || f.run_on_edit))
    }

    pub fn lore(&self, text: &str) -> String {
        self.apply(text, RegexPlacement::WorldInfo, None, |_| true)
    }

    fn apply(&self, text: &str, placement: RegexPlacement, depth: Option<i32>, allow: impl Fn(&RegexFields) -> bool) -> String {
        static GROUPS: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(?i)\{\{match\}\}|\$(\d+)").unwrap());
        let mut out = text.to_owned();
        for rule in &self.rules {
            let f = &rule.fields;
            if !allow(f)
                || !f.placement.contains(&placement)
                || depth.is_some_and(|d| f.min_depth.is_some_and(|min| d < min) || f.max_depth.is_some_and(|max| d > max))
            {
                continue;
            }
            let replace = |caps: &fancy_regex::Captures<'_, str>| {
                let expanded = GROUPS.replace_all(&f.replace_string, |m: &regex::Captures<'_>| {
                    let n = m.get(1).map_or(0, |n| n.as_str().parse().unwrap_or(usize::MAX));
                    let mut value = caps.get(n).map_or("", |v| v.as_str()).to_owned();
                    for trim in &f.trim_strings {
                        if !trim.is_empty() {
                            value = value.replace(trim, "");
                        }
                    }
                    value
                });
                self.names(&expanded, false)
            };
            if let Ok(std::borrow::Cow::Owned(value)) = rule.regex.try_replacen(&out, usize::from(!rule.global), replace) {
                out = value;
            }
        }
        out
    }
}
