//! 코어 플러그인: 껐다 켤 수 있는 부가 기능 목록 (Obsidian의 코어 플러그인처럼).
//!
//! 켜짐/꺼짐은 기능 설정(FeatureSetting, `feature-setting` 저장소)에 id별로 저장한다. 값이 없으면 목록의 기본값.
//! 위젯 하위 기능(widget.music 등)도 같은 저장소를 쓰지만 이 목록에는 없다 (위젯 설정 화면이 따로 다룬다).
//!
//! 기능을 끄면:
//! - 화면: 메뉴·설정 탭·패널에서 숨기고, 그 화면에 들어가면 "꺼져 있음"을 보여준다 (프론트 plugins 스토어)
//! - 백엔드: AI 결과에 영향을 주는 것은 여기서도 막는다 (정규식 적용, 캐릭터 이미지 키, HTML 서빙, 번역·음성·이미지 생성 호출)
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::{
    error::{AppError, ErrorCode, Result},
    models::settings::FeatureSetting,
    sys::settings::SettingsState,
};

/// 플러그인 id (기능 설정의 키). 바꾸면 저장된 켜짐/꺼짐이 사라지니 바꾸지 않는다.
pub mod id {
    pub const PHONE: &str = "phone";
    pub const GAME: &str = "game";
    /// 캐릭터 이미지 에셋 (<cg> 태그). 예전부터 쓰던 키를 그대로 쓴다.
    pub const IMAGES: &str = "chat.images";
    pub const HTML: &str = "html";
    pub const WIDGET: &str = "widget";
    /// 위젯 하위 기능: 바탕화면 시메지 (위젯 설정 화면에서 켬, 목록에는 없음)
    pub const WIDGET_MASCOT: &str = "widget.mascot";
    pub const REGEX: &str = "regex";
    pub const TRANSLATE: &str = "translate";
    pub const TTS: &str = "tts";
    pub const IMAGE_GEN: &str = "imagegen";
    /// 기기 사이 동기화 (2단계, ADR-011)
    pub const SYNC: &str = "sync";
    /// 사용자가 설치한 플러그인 (6-D, ADR-012)
    pub const COMMUNITY: &str = "community";
    /// 응답 저장 직전 메시지 검사·고침 (3-B, ADR-014)
    pub const LINT: &str = "lint";
    /// 기억 방식 "간단": 대화 요약 (3-D, ADR-016). `MEMORY_GRAPH`와 둘 중 하나만 켜진다
    pub const SUMMARY: &str = "summary";
    /// 기억 방식 "고급": 구조화 기억 그래프 (5-P, ADR-042) + 조각 요약 + 임베딩 검색·청크 회상(옛 `memory` 플러그인 흡수)
    pub const MEMORY_GRAPH: &str = "memory_graph";
    /// 없어진 옛 id (임베딩 검색). 시작할 때 저장값에서 지운다 (`normalize`)
    pub const LEGACY_MEMORY: &str = "memory";
    /// 대필 (5-D, ADR-018): 초안을 AI가 내 말투의 대사로 써 입력칸에 채움
    pub const GHOSTWRITE: &str = "ghostwrite";
    /// 슬래시 커맨드·빠른 답장 (5-E-20-5, ADR-025)
    pub const SLASH: &str = "slash";
    /// 상태창·변수 (5-F-4, ADR-029): 대화·전역 변수 보기·고치기, 상태창 고정 자리
    pub const STATUS: &str = "status";
    /// 캐릭터 일과 (스케줄, ADR-038 ①). 선톡·답장 반응은 폰 옵션이고 이 기능에 기대지 않는다
    pub const SCHEDULE: &str = "schedule";
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CorePlugin {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// 설정에 값이 없을 때
    pub default_enabled: bool,
    /// 데스크톱에서만 되는 기능 (모바일에서는 켜도 동작하지 않음)
    pub desktop_only: bool,
    pub enabled: bool,
    /// 켜면 꺼지는 짝 (기억 방식: summary ↔ memory_graph)
    pub exclusive_with: Option<&'static str>,
}

struct Def {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    default_enabled: bool,
    desktop_only: bool,
}

const CATALOG: &[Def] = &[
    Def {
        id: id::PHONE,
        name: "폰",
        description: "캐릭터와 메신저처럼 대화하는 폰 화면, 캐릭터 폰 엿보기",
        default_enabled: true,
        desktop_only: false,
    },
    Def {
        id: id::GAME,
        name: "게임 모드",
        description: "게임 만들기·가져오기와 플레이 (지도·이벤트·NPC 대화)",
        default_enabled: true,
        desktop_only: false,
    },
    Def {
        id: id::IMAGES,
        name: "캐릭터 이미지",
        description: "캐릭터 이미지 에셋을 AI에게 알려 주고 <cg> 태그로 대화에 표시",
        default_enabled: true,
        desktop_only: false,
    },
    // AI가 쓴 JS를 실행하므로 기본 꺼짐 (켜기 전에는 코드로만 보인다)
    Def {
        id: id::HTML,
        name: "HTML 렌더링",
        description: "AI 답변의 ```html``` 코드 블록을 격리된 창에서 실행해 보여줌 (JS 포함)",
        default_enabled: false,
        desktop_only: false,
    },
    Def {
        id: id::REGEX,
        name: "정규식",
        description: "메시지 글자를 찾아 바꾸는 정규식 (SillyTavern 정규식 가져오기)",
        default_enabled: true,
        desktop_only: false,
    },
    Def {
        id: id::WIDGET,
        name: "위젯",
        description: "바탕화면 위젯 (음악 플레이어 등)",
        default_enabled: false,
        desktop_only: true,
    },
    Def {
        id: id::TRANSLATE,
        name: "번역",
        description: "AI 답변을 내 언어로, 내 입력을 다른 언어로 번역 (연결한 AI로)",
        default_enabled: false,
        desktop_only: false,
    },
    Def {
        id: id::TTS,
        name: "음성 읽기",
        description: "AI 답변을 음성으로 읽어 줌 (OpenAI 호환 음성 API)",
        default_enabled: false,
        desktop_only: false,
    },
    Def {
        id: id::IMAGE_GEN,
        name: "이미지 생성",
        description: "직접 그림 만들기 및 응답 뒤 자동 생성 (NovelAI·OpenAI 호환)",
        default_enabled: false,
        desktop_only: false,
    },
    // 새 기능이라 기본 꺼짐. 켜도 사용자가 누를 때만 파일을 만들고 합친다 (API 키는 넘어가지 않음)
    Def {
        id: id::SYNC,
        name: "동기화",
        description: "다른 기기(PC·폰)와 캐릭터·대화·설정을 파일로 주고받아 합치기. API 키는 넘어가지 않음",
        default_enabled: false,
        desktop_only: false,
    },
    Def {
        id: id::LINT,
        name: "메시지 linter",
        description: "AI 응답의 닫히지 않은 태그·따옴표, 반복, 대사 대신 쓰기, 금지어, 길이 검사 및 자동 재생성(유료 옵션)",
        default_enabled: false,
        desktop_only: false,
    },
    Def {
        id: id::SUMMARY,
        name: "기억 (간단) · 대화 요약",
        description:
            "프롬프트 창 밖으로 밀려난 오래된 대화를 줄거리로 요약해 AI에게 전달. 켜면 쌓인 만큼 자동으로 요약하고 요금이 듦. 고급 기억과 함께 켤 수 없음",
        default_enabled: false,
        desktop_only: false,
    },
    Def {
        id: id::MEMORY_GRAPH,
        name: "기억 (고급) · 기억 그래프",
        description: "N개마다 요약·추출해 요약된 원문은 프롬프트에서 빼고, 사실·관계·약속을 노드로 회상. 뜻 검색 포함. 간단 기억과 함께 켤 수 없음",
        default_enabled: false,
        desktop_only: false,
    },
    Def {
        id: id::GHOSTWRITE,
        name: "대필",
        description: "내가 적은 초안을 AI가 내 말투의 다음 대사로 써서 입력칸에 채움 (보내지는 않음). 누를 때마다 응답 하나의 요금이 듦",
        default_enabled: false,
        desktop_only: false,
    },
    Def {
        id: id::SLASH,
        name: "슬래시 커맨드·빠른 답장",
        description: "입력칸에서 /로 시작하는 커맨드와 스크립트 실행 (SillyTavern 방식). /gen 같은 AI 커맨드는 실행할 때마다 응답 하나의 요금이 듦",
        default_enabled: false,
        desktop_only: false,
    },
    // 캐릭터 일과 (ADR-038 ①). AI 일과 만들기는 누를 때만 요금
    Def {
        id: id::SCHEDULE,
        name: "스케줄",
        description: "캐릭터마다 한 주 일과(지금 하는 일·바쁨). AI로 만들고, 켜 두면 선톡·답장 빠르기가 바쁨을 따름",
        default_enabled: false,
        desktop_only: false,
    },
    Def {
        id: id::STATUS,
        name: "상태창·변수",
        description: "대화의 변수를 보고 고치고, 메시지마다 뜨는 상태창을 한 곳에 모아 보여줌",
        default_enabled: false,
        desktop_only: false,
    },
    // 남이 만든 코드를 실행하므로 기본 꺼짐. 켜도 플러그인마다 따로 켜고 권한을 허락해야 돈다
    Def {
        id: id::COMMUNITY,
        name: "커뮤니티 플러그인",
        description: "직접 만들거나 받은 플러그인을 파일로 설치. 격리된 곳에서 허락한 권한만으로 동작",
        default_enabled: false,
        desktop_only: false,
    },
];

/// 둘 중 하나만 켜지는 짝 (기억 방식, 결정 1)
pub const EXCLUSIVE: &[(&str, &str)] = &[(id::SUMMARY, id::MEMORY_GRAPH)];

/// 켜면 꺼지는 짝
pub fn exclusive_with(plugin_id: &str) -> Option<&'static str> {
    EXCLUSIVE.iter().find_map(|&(a, b)| match plugin_id {
        x if x == a => Some(b),
        x if x == b => Some(a),
        _ => None,
    })
}

/// 저장값 정리 (앱 시작 시): 없어진 `memory` 키를 지우고, 배타 짝이 둘 다 켜져 있으면 뒤쪽(고급)만 남긴다.
/// 바뀌었으면 true (저장 필요)
pub fn normalize(setting: &mut FeatureSetting) -> bool {
    let mut changed = setting.feature.remove(id::LEGACY_MEMORY).is_some();
    for &(a, b) in EXCLUSIVE {
        if setting.feature.get(a).copied().unwrap_or(false) && setting.feature.get(b).copied().unwrap_or(false) {
            setting.feature.insert(a.to_string(), false);
            changed = true;
        }
    }
    changed
}

fn default_of(plugin_id: &str) -> bool {
    CATALOG.iter().find(|d| d.id == plugin_id).is_none_or(|d| d.default_enabled)
}

/// 저장값(없으면 기본값)으로 켜져 있는가
pub fn enabled_in(setting: &FeatureSetting, plugin_id: &str) -> bool {
    // 데스크톱 전용 기능(위젯)은 모바일에서 늘 꺼짐 (1-C-4)
    if cfg!(mobile) && is_desktop_only(plugin_id) {
        return false;
    }
    let on = setting.feature.get(plugin_id).copied().unwrap_or_else(|| default_of(plugin_id));
    // 동기화·옛 설정으로 배타 짝이 둘 다 켜져 있으면 뒤쪽(고급)만 켠 것으로 본다
    on && !EXCLUSIVE
        .iter()
        .any(|&(a, b)| a == plugin_id && setting.feature.get(b).copied().unwrap_or_else(|| default_of(b)))
}

/// 데스크톱 전용인가 (위젯 하위 기능 widget.* 포함)
fn is_desktop_only(plugin_id: &str) -> bool {
    let root = plugin_id.split('.').next().unwrap_or(plugin_id);
    CATALOG.iter().any(|d| d.desktop_only && d.id == root)
}

/// 앱 상태에서 켜져 있는가. 설정을 읽을 수 없으면 기본값.
pub fn is_enabled(app: &AppHandle, plugin_id: &str) -> bool {
    app.try_state::<SettingsState<FeatureSetting>>()
        .and_then(|s| s.0.lock().ok().map(|f| enabled_in(&f, plugin_id)))
        .unwrap_or_else(|| default_of(plugin_id))
}

/// 이미지 자동 생성이 활성화되어 있는가: 코어 플러그인 `imagegen`이 켜져 있고
/// 기기 전용 옵션 `PluginSetting.image_gen.auto_generate`가 켜져 있을 때만 true.
pub fn is_auto_image_enabled(app: &AppHandle) -> bool {
    if !is_enabled(app, id::IMAGE_GEN) {
        return false;
    }
    app.try_state::<SettingsState<crate::models::settings::PluginSetting>>()
        .and_then(|s| s.0.lock().ok().map(|p| p.image_gen.auto_generate))
        .unwrap_or(false)
}

/// 꺼져 있으면 오류 (번역·음성·이미지 생성처럼 호출 자체를 막을 때)
pub fn require(app: &AppHandle, plugin_id: &str) -> Result<()> {
    if is_enabled(app, plugin_id) {
        return Ok(());
    }
    let name = CATALOG.iter().find(|d| d.id == plugin_id).map_or(plugin_id, |d| d.name);
    Err(AppError::Validation {
        code: ErrorCode::InvalidInput,
        message: format!("'{name}' 기능이 꺼져 있습니다 (설정 > 코어 플러그인)"),
        details: Some(serde_json::json!({ "plugin": plugin_id })),
    })
}

pub fn list(setting: &FeatureSetting) -> Vec<CorePlugin> {
    CATALOG
        .iter()
        // 모바일에서는 데스크톱 전용 기능을 목록에서 뺀다 (설정 화면·메뉴에 나오지 않게)
        .filter(|d| !(cfg!(mobile) && d.desktop_only))
        .map(|d| CorePlugin {
            id: d.id,
            name: d.name,
            description: d.description,
            default_enabled: d.default_enabled,
            desktop_only: d.desktop_only,
            enabled: enabled_in(setting, d.id),
            exclusive_with: exclusive_with(d.id),
        })
        .collect()
}

/// 코어 플러그인 목록과 켜짐 상태. 켜고 끄기는 update_feature_setting(id, enabled).
#[tauri::command]
#[specta::specta]
pub fn list_core_plugins(state: State<'_, SettingsState<FeatureSetting>>) -> Result<Vec<CorePlugin>> {
    let setting = state.0.lock().map_err(|_| AppError::internal("feature setting lock poisoned"))?;
    Ok(list(&setting))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn saved_value_wins_over_default() {
        let mut s = FeatureSetting { feature: HashMap::new() };
        assert!(enabled_in(&s, id::PHONE));
        assert!(!enabled_in(&s, id::TRANSLATE));
        s.feature.insert(id::PHONE.into(), false);
        s.feature.insert(id::TRANSLATE.into(), true);
        assert!(!enabled_in(&s, id::PHONE));
        assert!(enabled_in(&s, id::TRANSLATE));
        // 목록에 없는 키(위젯 하위 기능 등)는 켜진 것으로 본다
        assert!(enabled_in(&s, "widget.music"));
    }

    #[test]
    fn memory_modes_are_exclusive() {
        let mut s = FeatureSetting { feature: HashMap::new() };
        assert_eq!(exclusive_with(id::SUMMARY), Some(id::MEMORY_GRAPH));
        assert_eq!(exclusive_with(id::MEMORY_GRAPH), Some(id::SUMMARY));
        assert_eq!(exclusive_with(id::PHONE), None);
        // 둘 다 true면 고급만
        s.feature.insert(id::SUMMARY.into(), true);
        s.feature.insert(id::MEMORY_GRAPH.into(), true);
        assert!(!enabled_in(&s, id::SUMMARY));
        assert!(enabled_in(&s, id::MEMORY_GRAPH));
        s.feature.insert(id::MEMORY_GRAPH.into(), false);
        assert!(enabled_in(&s, id::SUMMARY));
    }

    #[test]
    fn normalize_drops_legacy_memory_and_resolves_pairs() {
        let mut s = FeatureSetting { feature: HashMap::new() };
        assert!(!normalize(&mut s));
        s.feature.insert(id::LEGACY_MEMORY.into(), true);
        s.feature.insert(id::SUMMARY.into(), true);
        s.feature.insert(id::MEMORY_GRAPH.into(), true);
        assert!(normalize(&mut s));
        assert!(!s.feature.contains_key(id::LEGACY_MEMORY));
        assert_eq!(s.feature.get(id::SUMMARY), Some(&false));
        assert_eq!(s.feature.get(id::MEMORY_GRAPH), Some(&true));
        // 간단만 켜져 있던 경우는 그대로
        let mut s2 = FeatureSetting { feature: HashMap::new() };
        s2.feature.insert(id::LEGACY_MEMORY.into(), true);
        s2.feature.insert(id::SUMMARY.into(), true);
        assert!(normalize(&mut s2));
        assert_eq!(s2.feature.get(id::SUMMARY), Some(&true));
    }

    #[test]
    fn catalog_ids_are_unique() {
        let mut ids: Vec<_> = CATALOG.iter().map(|d| d.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), CATALOG.len());
    }

    #[test]
    fn catalog_ids_match_locale_settings_entries() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        for lang in ["ko", "en"] {
            let raw = std::fs::read_to_string(root.join(format!("src/locales/{lang}/settings.json"))).unwrap();
            let json: serde_json::Value = serde_json::from_str(&raw).unwrap();
            let items = json["corePlugins"]["items"].as_object().expect("corePlugins.items missing");
            for d in CATALOG {
                let locale_key = d.id.replace('.', "_");
                assert!(
                    items.contains_key(&locale_key),
                    "core plugin '{}' (key '{locale_key}') missing from src/locales/{lang}/settings.json corePlugins.items",
                    d.id
                );
            }
            for key in items.keys() {
                assert!(
                    CATALOG.iter().any(|d| d.id.replace('.', "_") == *key),
                    "orphan locale entry corePlugins.items.{key} in {lang}/settings.json not in CATALOG"
                );
            }
        }
    }
}
