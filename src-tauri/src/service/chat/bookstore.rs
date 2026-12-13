use super::{
    book_memory::{self, Evidence},
    scene,
};
use crate::{
    adapter::{ChatExtras, StopKind},
    db::conn::DbPool,
    error::{AppError, Result},
    models::ai_service::{ChatOptions, PromptMessage, PromptMessageItem, PromptRole},
    service::{
        ai::{AiRequest, AiService},
        app_prompts,
        prompt::token::count_tokens,
    },
    state::AppState,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::State;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

#[cfg(test)]
mod tests;

const YUNA: u8 = 3;
const MINJI: u8 = 5;
const ALL: u8 = 7;
const PLACE: &str = "서점";
const OPENING: &str = "약속한 토요일, 작은 서점의 셔터가 반쯤 내려와 있었다. 유나는 유리문 너머를 한참 들여다보다가 주머니에서 휴대폰을 꺼냈다.";

#[derive(Default)]
pub struct BookRequests(Mutex<Option<(String, CancellationToken)>>);

#[derive(Serialize, Deserialize, Clone, Debug, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BookLine {
    id: String,
    channel: String,
    author: String,
    text: String,
    day: u32,
    place: String,
    pinned: bool,
    audience: u8,
    hour: Option<u8>,
}

#[derive(Default, Serialize, Deserialize)]
struct Bundle {
    lines: Vec<BookLine>,
    pin: Option<(String, bool)>,
}

#[derive(Serialize, Debug, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BookView {
    branch: String,
    head: String,
    branches: Vec<(String, String)>,
    lines: Vec<BookLine>,
    interrupted: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum BookOp {
    Fork,
    Pin,
    Change,
    Call,
    Later,
    Write,
    Reply,
    Meet,
}

#[derive(Deserialize, Debug, Clone, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BookAction {
    branch: String,
    head: String,
    request_id: String,
    op: BookOp,
    party: u8,
    text: String,
    profile: Option<String>,
    preset: String,
}

fn invalid(msg: &str) -> AppError {
    AppError::validation(msg, None)
}
fn uid() -> String {
    uuid::Uuid::new_v4().to_string()
}
fn line(channel: &str, author: &str, text: &str, audience: u8, day: u32, hour: Option<u8>) -> BookLine {
    BookLine {
        id: uid(),
        channel: channel.into(),
        author: author.into(),
        text: text.into(),
        audience,
        day,
        hour,
        pinned: false,
        place: PLACE.into(),
    }
}
fn bundle(lines: Vec<BookLine>) -> Bundle {
    Bundle { lines, pin: None }
}

pub async fn initialize(pool: &DbPool) -> Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE book_attempts SET state='interrupted' WHERE state='pending'")
        .execute(&mut *tx)
        .await?;
    let first = bundle(vec![line(
        "scene",
        "서술",
        "지난주, 책방에서 헤어지기 전 우리는 토요일 오후 세 시에 다시 만나기로 했다.",
        ALL,
        1,
        Some(3),
    )]);
    let second = bundle(vec![
        line("scene", "서술", OPENING, ALL, 1, None),
        line("sms", "유나", "나 왔어. 안에서 두 번만 두드려 줘.", YUNA, 1, None),
    ]);
    for (id, prev, body) in [("promise", None, first), ("opening", Some("promise"), second)] {
        sqlx::query("INSERT OR IGNORE INTO book_bundles(id,prev,body) VALUES(?,?,?)")
            .bind(id)
            .bind(prev)
            .bind(serde_json::to_string(&body)?)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("INSERT OR IGNORE INTO book_branches VALUES('main','서점 앞','opening')")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

async fn load(pool: &DbPool, branch: &str) -> Result<BookView> {
    let head: String = sqlx::query_scalar("SELECT head FROM book_branches WHERE id=?")
        .bind(branch)
        .fetch_one(pool)
        .await?;
    let rows: Vec<String> = sqlx::query_scalar(
        "WITH RECURSIVE path(id,prev,body,n) AS (
      SELECT id,prev,body,0 FROM book_bundles WHERE id=?
      UNION ALL SELECT b.id,b.prev,b.body,path.n+1 FROM book_bundles b JOIN path ON b.id=path.prev
    ) SELECT body FROM path ORDER BY n DESC",
    )
    .bind(&head)
    .fetch_all(pool)
    .await?;
    let mut lines: Vec<BookLine> = Vec::new();
    for raw in rows {
        let b: Bundle = serde_json::from_str(&raw)?;
        if let Some((id, value)) = b.pin {
            if let Some(l) = lines.iter_mut().find(|l| l.id == id) {
                l.pinned = value;
            }
        }
        lines.extend(b.lines);
    }
    let branches = sqlx::query_as("SELECT id,title FROM book_branches ORDER BY rowid").fetch_all(pool).await?;
    let interrupted = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM book_attempts WHERE branch=? AND base=? AND state='interrupted')")
        .bind(branch)
        .bind(&head)
        .fetch_one(pool)
        .await?;
    Ok(BookView {
        branch: branch.into(),
        head,
        branches,
        lines,
        interrupted,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn book_load(state: State<'_, AppState>, branch: String) -> Result<BookView> {
    load(&state.db, &branch).await
}

#[tauri::command]
#[specta::specta]
pub async fn book_cancel(requests: State<'_, BookRequests>, request_id: String) -> Result<()> {
    if let Some((id, token)) = requests.0.lock().await.as_ref() {
        if *id == request_id {
            token.cancel();
        }
    }
    Ok(())
}

fn memory(lines: &[BookLine], party: u8, day: u32) -> book_memory::Recall {
    let labeled: Vec<String> = lines.iter().map(|l| format!("{} | {}: {}", l.channel, l.author, l.text)).collect();
    let evidence: Vec<_> = lines
        .iter()
        .zip(&labeled)
        .map(|(l, text)| Evidence {
            id: &l.id,
            audience: l.audience,
            hour: l.hour,
            text,
            pinned: l.pinned,
            day: l.day,
            place: &l.place,
        })
        .collect();
    book_memory::recall(&evidence, party, day, PLACE)
}

fn person(party: u8) -> &'static str {
    match party {
        YUNA => "유나",
        MINJI => "민지",
        _ => "유나와 민지",
    }
}

fn prompt(a: &BookAction, view: &BookView, day: u32) -> Result<PromptMessage> {
    let recall = memory(&view.lines, a.party, day);
    let time = recall
        .hour
        .map_or_else(|| "unconfirmed; ask without suggesting a time".to_owned(), |t| format!("{t} pm"));
    let rule = match a.op {
        BookOp::Meet => app_prompts::phone_meeting(&app_prompts::NO_PRESET),
        BookOp::Write => app_prompts::phone_story_texts(&app_prompts::NO_PRESET),
        _ => app_prompts::phone_mode(),
    };
    let system = format!(
        "{}\n{}\nSpeaker: {}. Day: {day}. Place: {PLACE}. Bookstore appointment: {time}.",
        a.preset.trim(),
        rule,
        person(a.party)
    );
    let user = format!("History:\n{}\nCurrent input:\n{}", recall.quotes.join("\n"), a.text.trim());
    let item = |role, content: String| PromptMessageItem {
        role,
        token: count_tokens(&content) as i64,
        content,
        images: vec![],
        source: None,
    };
    let messages = vec![item(PromptRole::System, system), item(PromptRole::User, user)];
    if messages.iter().map(|m| m.token).sum::<i64>() > 12000 {
        return Err(invalid("보낼 맥락이 12,000토큰을 넘었습니다. 고정한 문장이나 입력을 줄여 주세요."));
    }
    Ok(PromptMessage {
        chat_options: ChatOptions {
            max_tokens: Some(1024),
            stream: false,
            ..Default::default()
        },
        messages,
    })
}

fn rehearsal(a: &BookAction, view: &BookView, day: u32) -> String {
    let recall = memory(&view.lines, a.party, day);
    let asked = |t: &str| t.contains("두 번") && (t.contains("쳐") || t.contains("두드려"));
    let knock = a.op == BookOp::Reply && a.party == YUNA && asked(&a.text)
        || view.lines.iter().any(|l| {
            l.channel == "sms"
                && l.author == "나"
                && l.audience == YUNA
                && asked(&l.text)
                && recall.quotes.iter().any(|q| q.starts_with(&format!("[{}, ", l.id)))
        });
    match a.op {
        BookOp::Reply if a.text.contains("몇 시") || a.text.contains("몇시") || a.text.contains("약속") => recall
            .hour
            .map_or_else(|| "우리 서점에서 몇 시에 보기로 했지?".into(), |h| format!("오후 {h}시에 서점 앞에서 보자.")),
        BookOp::Reply if a.party == YUNA && knock => "알았어. 다음엔 내가 먼저 두 번. 잊지 않을게.".into(),
        BookOp::Reply => "응, 여기서 기다릴게.".into(),
        BookOp::Meet if a.party == YUNA && knock => "톡, 톡. 유리문을 두드리는 소리가 두 번 났다. 고개를 들자 유나가 입을 꾹 다문 채 웃고 있었다.".into(),
        BookOp::Meet => format!("문이 열리고 풍경이 울렸다. {}가 책 한 권을 가슴에 꼭 안고 서 있었다.", person(a.party)),
        _ => {
            let who = if a.party == MINJI { "민지" } else { "유나" };
            format!("{who}가 골목 모퉁이를 돌았다. 잠시 뒤 휴대폰이 짧게 울렸다.\n<sms from=\"{who}\">책갈피, 네 책 안에 넣어 뒀어.</sms>")
        }
    }
}

fn response(a: &BookAction, raw: &str, day: u32) -> Result<Bundle> {
    if raw.trim().is_empty() {
        return Err(invalid("빈 응답입니다. 장면을 바꾸지 않았습니다."));
    }
    let mut lines = Vec::new();
    let phone = a.op == BookOp::Reply;
    let channel = if !phone {
        "scene"
    } else if a.party == ALL {
        "group"
    } else {
        "sms"
    };
    if a.op != BookOp::Meet && !a.text.trim().is_empty() {
        lines.push(line(channel, "나", a.text.trim(), a.party, day, None));
    }
    if phone {
        lines.push(line(channel, person(a.party), raw.trim(), a.party, day, None));
    } else if a.op == BookOp::Meet {
        lines.push(line("scene", "서술", raw.trim(), a.party, day, None));
    } else {
        let parts = scene::split(raw, false);
        let valid = parts.texts.iter().all(|s| match s.from.as_deref() {
            Some(who @ ("유나" | "민지")) => a.party == ALL || who == person(a.party),
            _ => false,
        });
        if !valid || parts.texts.is_empty() {
            lines.push(line("scene", "서술", raw.trim(), a.party, day, None));
        } else {
            if !parts.story.is_empty() {
                lines.push(line("scene", "서술", &parts.story, a.party, day, None));
            }
            for sms in parts.texts {
                let recipient = if sms.from.as_deref() == Some("민지") { MINJI } else { YUNA };
                lines.push(line("sms", person(recipient), &sms.body, recipient, day, None));
            }
        }
    }
    Ok(bundle(lines))
}
async fn generate(ai: &AiService, a: &BookAction, view: &BookView, day: u32, cancel: &CancellationToken) -> Result<Bundle> {
    let output = if let Some(profile) = &a.profile {
        let request = AiRequest {
            profile_id: profile.clone(),
            model: None,
            prompt: prompt(a, view, day)?,
        };
        let result = ai.generate_ext(request, ChatExtras::default(), cancel, |_| {}).await?;
        if !matches!(result.stop, StopKind::End | StopKind::Other) {
            return Err(invalid("응답이 중단되어 저장하지 않았습니다."));
        }
        result.response.content
    } else {
        rehearsal(a, view, day)
    };
    response(a, &output, day)
}

async fn record(pool: &DbPool, a: &BookAction, body: Bundle, generated: bool, cancel: &CancellationToken) -> Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("INSERT INTO book_bundles(id,prev,body) VALUES(?,?,?)")
        .bind(&a.request_id)
        .bind(&a.head)
        .bind(serde_json::to_string(&body)?)
        .execute(&mut *tx)
        .await?;
    let changed = sqlx::query("UPDATE book_branches SET head=? WHERE id=? AND head=?")
        .bind(&a.request_id)
        .bind(&a.branch)
        .bind(&a.head)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if changed != 1 {
        return Err(invalid("다른 창에서 장면이 바뀌었습니다. 다시 열어 주세요."));
    }
    if generated {
        sqlx::query("UPDATE book_attempts SET state='done' WHERE id=?")
            .bind(&a.request_id)
            .execute(&mut *tx)
            .await?;
    }
    if cancel.is_cancelled() {
        return Err(invalid("생성을 중지했습니다."));
    }
    tx.commit().await?;
    Ok(())
}

async fn execute(pool: &DbPool, ai: &AiService, a: &BookAction, token: &CancellationToken) -> Result<BookView> {
    if uuid::Uuid::parse_str(&a.request_id).is_err() || !matches!(a.party, YUNA | MINJI | ALL) || a.text.len() > 24000 || a.preset.len() > 16000 {
        return Err(invalid("요청을 확인해 주세요."));
    }
    let view = load(pool, &a.branch).await?;
    if a.head != view.head {
        if view.head == a.request_id {
            return Ok(view);
        }
        return Err(invalid("이야기가 바뀌었습니다. 다시 열어 주세요."));
    }
    let day = view.lines.last().map_or(1, |l| l.day);
    let body = match a.op {
        BookOp::Fork => {
            let target = view
                .lines
                .iter()
                .find(|l| l.id == a.text && l.channel == "scene")
                .ok_or_else(|| invalid("갈라 쓸 문단이 없습니다."))?;
            let id: String = sqlx::query_scalar(
                "WITH RECURSIVE path(id,prev,body) AS (
                SELECT id,prev,body FROM book_bundles WHERE id=?
                UNION ALL SELECT b.id,b.prev,b.body FROM book_bundles b JOIN path ON b.id=path.prev
            ) SELECT path.id FROM path,json_each(path.body,'$.lines') l WHERE json_extract(l.value,'$.id')=?",
            )
            .bind(&view.head)
            .bind(&target.id)
            .fetch_one(pool)
            .await?;
            sqlx::query("INSERT INTO book_branches VALUES(?,?,?)")
                .bind(&a.request_id)
                .bind(format!("갈래 {} · {}", view.branches.len(), target.text.chars().take(13).collect::<String>()))
                .bind(id)
                .execute(pool)
                .await?;
            return load(pool, &a.request_id).await;
        }
        BookOp::Pin => {
            let l = view
                .lines
                .iter()
                .find(|l| l.id == a.text && l.author == "나" && l.channel == "sms" && l.hour.is_none())
                .ok_or_else(|| invalid("내가 보낸 개인 문자만 기억으로 남길 수 있습니다."))?;
            Bundle {
                pin: Some((l.id.clone(), !l.pinned)),
                ..Default::default()
            }
        }
        BookOp::Change => bundle(vec![
            line("sms", "유나", "다섯 시로 바꾸자. 괜찮아?", YUNA, day, Some(5)),
            line("sms", "나", "응. 다섯 시에 봐.", YUNA, day, Some(5)),
            line("sms", "유나", "민지 줄 선물을 고르려고. 아직 비밀이야.", YUNA, day, None),
        ]),
        BookOp::Call => {
            if memory(&view.lines, YUNA, day).hour != Some(5) {
                return Err(invalid("아직 5시로 바꾸지 않았습니다."));
            }
            bundle(vec![line("call", "나", "민지야, 서점에서 다섯 시에 보자.", MINJI, day, Some(5))])
        }
        BookOp::Later => bundle(vec![line(
            "scene",
            "서술",
            "한 달 뒤, 다시 그 서점 앞이었다. 전과 같은 자리에 낡은 팻말이 걸려 있었다.",
            ALL,
            day + 30,
            None,
        )]),
        BookOp::Write | BookOp::Meet | BookOp::Reply => {
            let scene_audience = view.lines.iter().rev().find(|l| l.channel == "scene").map_or(ALL, |l| l.audience);
            if a.op == BookOp::Write && a.party != scene_audience || a.op == BookOp::Meet && a.party == ALL {
                return Err(invalid("장면에 참여할 사람을 확인해 주세요."));
            }
            let claimed = sqlx::query("INSERT OR IGNORE INTO book_attempts SELECT ?,id,head,'pending' FROM book_branches WHERE id=? AND head=?")
                .bind(&a.request_id)
                .bind(&a.branch)
                .bind(&a.head)
                .execute(pool)
                .await?
                .rows_affected();
            if claimed != 1 {
                return Err(invalid("이미 처리했거나 진행 중인 요청입니다."));
            }
            let result = async {
                if token.is_cancelled() {
                    return Err(invalid("생성을 중지했습니다."));
                }
                let body = generate(ai, a, &view, day, token).await?;
                record(pool, a, body, true, token).await
            }
            .await;
            if let Err(error) = result {
                sqlx::query("UPDATE book_attempts SET state='failed' WHERE id=? AND state='pending'")
                    .bind(&a.request_id)
                    .execute(pool)
                    .await?;
                return Err(error);
            }
            return load(pool, &a.branch).await;
        }
    };
    record(pool, a, body, false, token).await?;
    load(pool, &a.branch).await
}

#[tauri::command]
#[specta::specta]
pub async fn book_action(state: State<'_, AppState>, requests: State<'_, BookRequests>, ai: State<'_, Arc<AiService>>, action: BookAction) -> Result<BookView> {
    let token = CancellationToken::new();
    {
        let mut running = requests.0.lock().await;
        if running.is_some() {
            return Err(invalid("앞선 요청이 끝날 때까지 기다려 주세요."));
        }
        *running = Some((action.request_id.clone(), token.clone()));
    }
    let result = execute(&state.db, &ai, &action, &token).await;
    *requests.0.lock().await = None;
    result
}
