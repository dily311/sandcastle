//! 이야기 회상: 지금 자리에 있는 사람들이 함께 겪은 사건만 보고
//! 약속 시각과 인용할 대사를 고른다.
//!
//! - `lines`는 채택된 조상 사건만, 시간 순서대로 들어온다.
//! - 오늘(`day`) 뒤의 사건은 보지 않는다.
//! - 대사는 청중이 지금 자리의 상위집합일 때만 인용한다. 시각을 바꾼 사건(typed hour)은 인용하지 않는다.
//! - 시각이 바뀐 뒤에는 그 전의 고정되지 않은 대사를 버려, 낡은 시각이 다시 떠오르지 않게 한다.

use std::collections::HashSet;

const ME: u8 = 1;
const YUNA: u8 = 2;
const MINJI: u8 = 4;
const RECENT_LIMIT: usize = 12;

#[derive(Debug, Clone, Copy)]
pub(super) struct Evidence<'a> {
    pub id: &'a str,
    pub audience: u8,
    pub hour: Option<u8>,
    pub text: &'a str,
    pub pinned: bool,
    pub day: u32,
    pub place: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Recall {
    pub hour: Option<u8>,
    pub quotes: Vec<String>,
}

pub(super) fn recall(lines: &[Evidence<'_>], party: u8, day: u32, place: &str) -> Recall {
    // 1:1(나+한 사람) 또는 셋 모두만 허용. 나머지는 닫는다.
    let npc = match party {
        p if p == ME | YUNA => Some(YUNA),
        p if p == ME | MINJI => Some(MINJI),
        p if p == ME | YUNA | MINJI => None,
        _ => return Recall::default(),
    };

    let visible: Vec<(usize, &Evidence<'_>)> = lines.iter().enumerate().filter(|(_, line)| line.day <= day).collect();

    let latest_typed = |who: u8| visible.iter().rev().find(|(_, line)| line.hour.is_some() && line.audience & who != 0).copied();

    let (hour, cutoff) = match npc {
        Some(npc) => {
            let latest = latest_typed(npc);
            // 그 사람이 마지막으로 아는 시각을 내가 들었을 때만 말한다.
            let hour = latest.filter(|(_, line)| line.audience & ME != 0).and_then(|(_, line)| line.hour);
            (hour, latest.map(|(index, _)| index))
        }
        None => {
            let values = [ME, YUNA, MINJI].map(|who| latest_typed(who).and_then(|(_, l)| l.hour));
            let hour = match values {
                [Some(a), Some(b), Some(c)] if a == b && b == c => Some(a),
                _ => None,
            };
            let cutoff = visible.iter().rev().find(|(_, line)| line.hour.is_some()).map(|(index, _)| *index);
            (hour, cutoff)
        }
    };

    let quotable = |line: &Evidence<'_>| line.hour.is_none() && line.audience & party == party;

    let pinned = visible
        .iter()
        .filter(|(_, line)| quotable(line) && line.pinned && line.place == place && line.audience == party)
        .map(|(index, _)| *index);

    let recent: Vec<usize> = visible
        .iter()
        .rev()
        .filter(|(index, line)| quotable(line) && cutoff.is_none_or(|cut| *index > cut))
        .take(RECENT_LIMIT)
        .map(|(index, _)| *index)
        .collect();

    let mut picked: Vec<usize> = pinned.chain(recent).collect();
    picked.sort_unstable();
    picked.dedup();

    let mut seen = HashSet::new();
    let quotes = picked
        .into_iter()
        .filter_map(|index| {
            let line = &lines[index];
            seen.insert(line.id)
                .then(|| format!("[{}, {} days ago] {}", line.id, day.saturating_sub(line.day), line.text))
        })
        .collect();

    Recall { hour, quotes }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev<'a>(id: &'a str, audience: u8, hour: Option<u8>, text: &'a str) -> Evidence<'a> {
        Evidence {
            id,
            audience,
            hour,
            text,
            pinned: false,
            day: 1,
            place: "cafe",
        }
    }

    fn q(id: &str, ago: u32, text: &str) -> String {
        format!("[{id}, {ago} days ago] {text}")
    }

    #[test]
    fn fails_closed_on_other_masks() {
        let lines = [ev("a", 7, None, "hi"), ev("b", 7, Some(3), "set")];
        for party in [0u8, 1, 2, 4, 6, 8, 15, 255] {
            assert_eq!(recall(&lines, party, 1, "cafe"), Recall::default(), "party {party}");
        }
    }

    #[test]
    fn mixed_audience_only_supersets_are_quoted() {
        let lines = [
            ev("a", 3, None, "me-yuna"),
            ev("b", 5, None, "me-minji"),
            ev("c", 7, None, "all"),
            ev("d", 6, None, "yuna-minji"),
            ev("e", 1, None, "me alone"),
            ev("f", 2, None, "yuna alone"),
        ];
        let yuna = recall(&lines, 3, 1, "cafe");
        assert_eq!(yuna.quotes, vec![q("a", 0, "me-yuna"), q("c", 0, "all")]);
        let minji = recall(&lines, 5, 1, "cafe");
        assert_eq!(minji.quotes, vec![q("b", 0, "me-minji"), q("c", 0, "all")]);
        let group = recall(&lines, 7, 1, "cafe");
        assert_eq!(group.quotes, vec![q("c", 0, "all")]);
        assert_eq!(yuna.hour, None);
    }

    #[test]
    fn typed_hour_lines_are_never_quoted() {
        let lines = [ev("a", 3, Some(5), "meet at 5"), ev("b", 3, None, "ok")];
        let r = recall(&lines, 3, 1, "cafe");
        assert_eq!(r.hour, Some(5));
        assert_eq!(r.quotes, vec![q("b", 0, "ok")]);
    }

    #[test]
    fn future_lines_are_excluded() {
        let mut later = ev("late", 3, None, "tomorrow talk");
        later.day = 9;
        let mut later_hour = ev("lh", 3, Some(9), "change");
        later_hour.day = 9;
        let lines = [ev("a", 3, Some(3), "set"), ev("b", 3, None, "now"), later, later_hour];
        let r = recall(&lines, 3, 4, "cafe");
        assert_eq!(r.hour, Some(3));
        assert_eq!(r.quotes, vec![q("b", 3, "now")]);
    }

    #[test]
    fn days_ago_is_counted_from_today() {
        let mut old = ev("old", 7, None, "long ago");
        old.day = 2;
        let r = recall(&[old], 7, 10, "cafe");
        assert_eq!(r.quotes, vec![q("old", 8, "long ago")]);
    }

    #[test]
    fn npc_hour_needs_me_to_have_heard_it() {
        let lines = [ev("a", 3, Some(3), "with me"), ev("b", 6, Some(5), "without me")];
        assert_eq!(recall(&lines, 3, 1, "cafe").hour, None);
        assert_eq!(recall(&lines, 5, 1, "cafe").hour, None);
        let only_with_me = [ev("a", 3, Some(3), "with me")];
        assert_eq!(recall(&only_with_me, 3, 1, "cafe").hour, Some(3));
        assert_eq!(recall(&only_with_me, 5, 1, "cafe").hour, None);
    }

    #[test]
    fn group_before_and_after_call() {
        let lines = [
            ev("g1", 7, Some(3), "we meet at 3"),
            ev("g2", 7, None, "see you all at 3"),
            ev("call", 3, Some(5), "yuna: let's make it 5"),
            ev("c2", 3, None, "ok 5 then"),
            ev("g3", 7, Some(5), "everyone: 5"),
            ev("g4", 7, None, "see you all at 5"),
        ];

        let before = recall(&lines[..2], 7, 1, "cafe");
        assert_eq!(before.hour, Some(3));
        assert_eq!(before.quotes, vec![q("g2", 0, "see you all at 3")]);

        let after_call = recall(&lines[..4], 7, 1, "cafe");
        assert_eq!(after_call.hour, None, "minji still thinks 3");
        assert!(after_call.quotes.is_empty(), "stale group talk must not resurface");

        let yuna = recall(&lines[..4], 3, 1, "cafe");
        assert_eq!(yuna.hour, Some(5));
        assert_eq!(yuna.quotes, vec![q("c2", 0, "ok 5 then")]);

        let minji = recall(&lines[..4], 5, 1, "cafe");
        assert_eq!(minji.hour, Some(3), "minji did not hear the call");
        assert_eq!(minji.quotes, vec![q("g2", 0, "see you all at 3")]);

        let regrouped = recall(&lines, 7, 1, "cafe");
        assert_eq!(regrouped.hour, Some(5));
        assert_eq!(regrouped.quotes, vec![q("g4", 0, "see you all at 5")]);
    }

    #[test]
    fn pinned_private_same_place_survives_300_lines() {
        let ids: Vec<String> = (0..300).map(|i| format!("n{i}")).collect();
        let mut lines = vec![
            Evidence {
                pinned: true,
                ..ev("pin", 3, None, "our secret")
            },
            Evidence {
                pinned: true,
                place: "park",
                ..ev("pin-park", 3, None, "elsewhere")
            },
            Evidence {
                pinned: true,
                ..ev("pin-group", 7, None, "group pin")
            },
        ];
        lines.extend(ids.iter().map(|id| ev(id, 7, None, "chatter")));

        let r = recall(&lines, 3, 1, "cafe");
        let mut expected = vec![q("pin", 0, "our secret")];
        expected.extend((288..300).map(|i| q(&format!("n{i}"), 0, "chatter")));
        assert_eq!(r.quotes, expected);

        let elsewhere = recall(&lines, 3, 1, "park");
        assert_eq!(elsewhere.quotes[0], q("pin-park", 0, "elsewhere"));
        assert_eq!(elsewhere.quotes.len(), 13);
    }

    #[test]
    fn pinned_private_survives_hour_change_but_raw_does_not() {
        let lines = [
            Evidence {
                pinned: true,
                ..ev("pin", 3, None, "remember this")
            },
            ev("old", 3, None, "see you at 3"),
            ev("t", 3, Some(5), "change to 5"),
            ev("new", 3, None, "see you at 5"),
        ];
        let r = recall(&lines, 3, 1, "cafe");
        assert_eq!(r.hour, Some(5));
        assert_eq!(r.quotes, vec![q("pin", 0, "remember this"), q("new", 0, "see you at 5")]);
    }

    #[test]
    fn one_on_one_ignores_changes_the_npc_did_not_see() {
        let lines = [
            ev("t1", 3, Some(3), "set 3"),
            ev("r1", 3, None, "see you at 3"),
            ev("t2", 5, Some(5), "minji: 5"),
        ];
        let r = recall(&lines, 3, 1, "cafe");
        assert_eq!(r.hour, Some(3));
        assert_eq!(r.quotes, vec![q("r1", 0, "see you at 3")]);
    }

    #[test]
    fn duplicate_ids_are_quoted_once() {
        let lines = [
            Evidence {
                pinned: true,
                ..ev("same", 3, None, "first")
            },
            ev("same", 3, None, "second"),
        ];
        let r = recall(&lines, 3, 1, "cafe");
        assert_eq!(r.quotes, vec![q("same", 0, "first")]);
    }

    #[test]
    fn all_1296_histories_of_four_updates() {
        let choices: Vec<(u8, u8)> = [3u8, 5, 7].iter().flat_map(|&a| [3u8, 5].map(move |h| (a, h))).collect();
        assert_eq!(choices.len(), 6);

        let raw_ids: Vec<String> = (0..4).map(|i| format!("r{i}")).collect();
        let typed_ids: Vec<String> = (0..4).map(|i| format!("t{i}")).collect();
        let texts: Vec<String> = [3u8, 5].iter().map(|h| format!("see you at {h}")).collect();
        let text_for = |h: u8| if h == 3 { &texts[0] } else { &texts[1] };

        let mut count = 0;
        for code in 0..6usize.pow(4) {
            let history: Vec<(u8, u8)> = (0..4).map(|i| choices[(code / 6usize.pow(i)) % 6]).collect();
            let mut lines = Vec::new();
            for (i, &(audience, hour)) in history.iter().enumerate() {
                lines.push(ev(&typed_ids[i], audience, Some(hour), "change"));
                lines.push(ev(&raw_ids[i], audience, None, text_for(hour)));
            }

            let known = |who: u8| history.iter().enumerate().rev().find(|(_, (a, _))| a & who != 0);

            for (party, npc) in [(3u8, YUNA), (5u8, MINJI)] {
                let r = recall(&lines, party, 1, "cafe");
                match known(npc) {
                    Some((i, &(_, h))) => {
                        assert_eq!(r.hour, Some(h), "{history:?} party {party}");
                        assert_eq!(r.quotes, vec![q(&raw_ids[i], 0, text_for(h))], "{history:?} party {party}");
                    }
                    None => {
                        assert_eq!(r.hour, None, "{history:?} party {party}");
                        assert!(r.quotes.is_empty(), "{history:?} party {party}");
                    }
                }
            }

            let group = recall(&lines, 7, 1, "cafe");
            let values = [ME, YUNA, MINJI].map(|w| known(w).map(|(_, &(_, h))| h));
            let expected_hour = match values {
                [Some(a), Some(b), Some(c)] if a == b && b == c => Some(a),
                _ => None,
            };
            assert_eq!(group.hour, expected_hour, "{history:?} group");
            let (last_audience, last_hour) = history[3];
            if last_audience == 7 {
                assert_eq!(group.hour, Some(last_hour));
                assert_eq!(group.quotes, vec![q(&raw_ids[3], 0, text_for(last_hour))]);
            } else {
                assert!(group.quotes.is_empty(), "{history:?} group");
            }
            for quote in &group.quotes {
                assert!(quote.ends_with(&format!("at {}", group.hour.unwrap())));
            }
            count += 1;
        }
        assert_eq!(count, 1296);
    }
}
