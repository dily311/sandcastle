use crate::{
    ipc::NotifyOpenPayloadV1,
    notify::{self, Bound},
    AppState,
};
use std::collections::{BTreeMap, BTreeSet};
use story_core as s;

#[derive(Clone, Default)]
pub(crate) struct Inbox {
    pub characters: BTreeSet<String>,
    // One newest delivery per room. No preview text is retained.
    pub rooms: BTreeMap<(String, String), Bound>,
}

impl Inbox {
    pub fn select_many(&mut self, next: BTreeSet<String>) {
        self.rooms
            .retain(|_, bound| bound.delivery.as_ref().is_some_and(|(_, _, actor)| next.contains(actor)));
        self.characters = next;
    }
    pub(crate) fn rooms_for(&self, character: &str) -> Vec<((String, String), Bound)> {
        if !self.characters.contains(character) {
            return vec![];
        }
        self.rooms
            .iter()
            .filter(|(_, bound)| bound.delivery.as_ref().is_some_and(|(_, _, actor)| actor == character))
            .map(|(key, bound)| (key.clone(), bound.clone()))
            .collect()
    }
    pub fn receive(&mut self, input: &notify::NotifyInput) {
        let (Some(channel), Some(bound)) = (&input.open.channel, &input.bound) else {
            return;
        };
        let Some((uid, seq, actor)) = &bound.delivery else { return };
        if !channel.starts_with("dm:") || !self.characters.contains(actor) {
            return;
        }
        let key = (bound.story_id.clone(), channel.clone());
        if self
            .rooms
            .get(&key)
            .and_then(|b| b.delivery.as_ref())
            .is_some_and(|(old, n, _)| old == uid || n > seq)
        {
            return;
        }
        self.rooms.insert(key, bound.clone());
    }
}

pub(crate) fn unread(tx: &s::StoryTransaction<'_>, channel: &str, bound: &Bound) -> s::Result<bool> {
    let (Some(persona), Some((uid, seq, actor))) = (&bound.persona, &bound.delivery) else {
        return Ok(false);
    };
    let story = &bound.story_id;
    s::VisibilityFence {
        visibility_epoch: Some(bound.epoch),
        restore_generation: Some(bound.generation),
    }
    .check(tx)?;
    let scope = s::authorize_visibility_scope(tx, story, Some(channel), Some(&[persona.clone(), actor.clone()]))?;
    if scope.persona.as_ref() != Some(persona) || actor == persona || !channel.starts_with("dm:") {
        return Ok(false);
    }
    let e = s::authorize_event_access(tx, story, *seq)?;
    if e.uid != *uid
        || e.deleted
        || e.purged
        || e.channel != channel
        || e.actor_id.as_ref() != Some(actor)
        || e.kind != "assistant"
        || !e.audience_ids.contains(persona)
    {
        return Ok(false);
    }
    Ok(tx
        .prepare_cached(
            "SELECT 1 FROM story_threads t JOIN story s ON s.id=t.story_id
        LEFT JOIN thread_read_states r ON r.story_id=t.story_id AND r.thread_id=t.id AND r.viewer_id=?3
        WHERE t.story_id=?1 AND t.channel=?2 AND t.surface_kind='dm' AND NOT t.muted
        AND t.deleted_at IS NULL AND s.deleted_at IS NULL AND coalesce(r.last_read_seq,0)<?4
        AND ?3 IN (SELECT value FROM json_each(t.participant_ids_json))
        AND ?5 IN (SELECT value FROM json_each(t.participant_ids_json))",
        )?
        .exists((story, channel, persona, seq, actor))?)
}

fn unlocked() -> bool {
    use windows::{core::PWSTR, Win32::System::RemoteDesktop::*};
    let mut ptr = PWSTR::null();
    let mut len = 0;
    // SAFETY: the session API owns a WTSINFOEXW buffer on success. Check level and
    // length before accessing the union, then free once, including unknown versions.
    unsafe {
        if WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut ptr, &mut len).is_err() || ptr.is_null() {
            return false;
        }
        let ok = len as usize >= std::mem::size_of::<WTSINFOEXW>() && {
            let info = &*ptr.0.cast::<WTSINFOEXW>();
            info.Level == 1 && info.Data.WTSInfoExLevel1.SessionState == WTSActive && info.Data.WTSInfoExLevel1.SessionFlags == WTS_SESSIONSTATE_UNLOCK as i32
        };
        WTSFreeMemory(ptr.0.cast());
        ok
    }
}

fn visible(cfg: &crate::ipc::NotifySettingsV1, minutes: u32, unlocked: bool) -> bool {
    unlocked && !cfg.disguise_mode && notify::allowed(cfg, minutes, false)
}

pub async fn targets(state: &AppState, character: &str) -> Vec<NotifyOpenPayloadV1> {
    let service = &state.notify;
    let permitted = || {
        let cfg = service.settings();
        visible(&cfg, notify::now_minutes(), unlocked())
    };
    let rooms = service.inbox.lock().unwrap_or_else(|e| e.into_inner()).rooms_for(character);
    if rooms.is_empty() || !permitted() {
        return vec![];
    }
    let Some(store) = state.store.get() else { return vec![] };
    let Ok(checks) = store
        .db
        .execute_read(move |tx| {
            Ok(rooms
                .into_iter()
                .map(|(key, b)| {
                    let valid = unread(tx, &key.1, &b).unwrap_or(false);
                    (key, b, valid)
                })
                .collect::<Vec<_>>())
        })
        .await
    else {
        return vec![];
    };
    if !permitted() {
        return vec![];
    }
    let mut live = service.inbox.lock().unwrap_or_else(|e| e.into_inner());
    if !live.characters.contains(character) {
        return vec![];
    }
    checks
        .into_iter()
        .filter_map(|(key, b, valid)| {
            if live.rooms.get(&key) != Some(&b) {
                return None;
            }
            if !valid {
                live.rooms.remove(&key);
                return None;
            }
            Some(NotifyOpenPayloadV1 {
                story_id: Some(key.0),
                channel: Some(key.1),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shimeji_quiet_disguised_disabled_and_locked_sessions_hide_the_envelope() {
        let mut cfg = crate::ipc::NotifySettingsV1::default();
        assert!(visible(&cfg, 0, true));
        assert!(!visible(&cfg, 0, false));
        cfg.quiet_hours.enabled = true;
        assert!(!visible(&cfg, 0, true));
        assert!(visible(&cfg, 600, true));
        cfg.disguise_mode = true;
        assert!(!visible(&cfg, 600, true));
        cfg.disguise_mode = false;
        cfg.enabled = false;
        assert!(!visible(&cfg, 600, true));
    }
}
