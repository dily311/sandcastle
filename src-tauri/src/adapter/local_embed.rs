//! 임베딩 백엔드 추상화 (`EmbeddingBackend`) & 2차 온디바이스 로컬 임베딩 가드 (5-P-6, ADR-042).
#![allow(dead_code)]
//!
//! - **3가지 실행 모드(`EmbeddingMode`)**:
//!   1. `local_only`: 로컬 임베딩(Ollama/LM Studio 1차, 온디바이스 2차) + 로컬 단순 추출
//!   2. `remote_api_only`: 외부 임베딩 API + 외부 LLM API (Android 저사양 기기 권장)
//!   3. `local_embed_remote_extract`: 로컬 임베딩 + 외부 LLM API (비용·품질·프라이버시 균형)
//! - **온디바이스(EmbeddingGemma 계열) 안전 가드**:
//!   - **Lazy Init & 옵트인 다운로드**: 모델 미다운로드 또는 약관 미동의 시 자동 다운로드하지 않고 명시적 안내 에러 반환.
//!   - **`float16` 금지**: EmbeddingGemma 계열의 NaN/조용한 품질 저하를 막기 위해 `LocalDtype::Fp16`을 거부(`bf16`/`fp32`/검증 양자화만 허용).
//!   - **텍스트 전용 로드**: 멀티모달 가중치 비활성화(`text_only == true` 필수), MRL 차원(`256`/`512`/`768`)을 `model_key`에 포함.
//!   - **쿼리/문서 Task Prefix 분리**: `EmbedTask::Query`와 `EmbedTask::Document`에 서로 다른 접두사를 적용해 `memory.db.vectors(role)`와 정합 유지.
//!   - **Android RAM 가드**: 사용 가능 메모리 상한(`available_ram_mb`)이 모델 요구치 미만이면 로드를 차단.
//!   - **로더 초기화 Sanity Check**: 고정 테스트 문장 쌍으로 NaN/Inf/영벡터/유사도 역전을 검증.

use std::{path::PathBuf, sync::Arc};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::{
    adapter::{l2_normalize, EmbedTask, Embeddings},
    error::{AppError, Result},
    service::ai::{AiService, EmbedInput},
};

/// 사용자 선택 3모드 (설계 문서 8장)
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum EmbeddingMode {
    LocalOnly,
    #[default]
    RemoteApiOnly,
    LocalEmbedRemoteExtract,
}

/// 온디바이스 로컬 모델 정밀도/양자화 포맷 (`Fp16`은 EmbeddingGemma NaN 방지 정책으로 금지)
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum LocalDtype {
    Fp32,
    #[default]
    Bf16,
    Q8_0,
    Q4KM,
    /// 금지됨: EmbeddingGemma 계열은 fp16에서 NaN/조용한 품질 저하가 발생
    Fp16,
}

impl LocalDtype {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fp32 => "fp32",
            Self::Bf16 => "bf16",
            Self::Q8_0 => "q8_0",
            Self::Q4KM => "q4_k_m",
            Self::Fp16 => "fp16",
        }
    }

    pub const fn min_required_ram_mb(self) -> u32 {
        match self {
            Self::Fp32 => 1600,
            Self::Bf16 => 900,
            Self::Q8_0 => 550,
            Self::Q4KM => 380,
            Self::Fp16 => 900,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LocalEmbedConfig {
    /// 기본: `google/embeddinggemma-300m`
    pub model_id: String,
    pub dtype: LocalDtype,
    /// MRL 축소 차원 (예: 256, 512, 768). 설정 시 `model_key`에 포함되어 벡터 캐시 충돌 방지
    pub mrl_dim: Option<u32>,
    /// 멀티모달 비활성화(텍스트 인코더 전용) — 반드시 true
    pub text_only: bool,
    /// 옵트인 다운로드된 로컬 모델 파일 경로 (없으면 미설치)
    pub model_path: Option<String>,
    /// Gemma Terms of Use 등 모델 약관 동의 여부 (옵트인 다운로드 게이트)
    pub terms_accepted: bool,
    /// 기기에서 허용할 최대 RAM 예산(MB, Android 저사양 가드)
    pub available_ram_mb: u32,
}

impl Default for LocalEmbedConfig {
    fn default() -> Self {
        Self {
            model_id: "google/embeddinggemma-300m".into(),
            dtype: LocalDtype::Bf16,
            mrl_dim: Some(512),
            text_only: true,
            model_path: None,
            terms_accepted: false,
            available_ram_mb: 1024,
        }
    }
}

impl LocalEmbedConfig {
    /// MRL 차원·정밀도를 포함한 캐시 키(`memory.db.vectors.model_key`)
    pub fn model_key(&self) -> String {
        match self.mrl_dim {
            Some(d) => format!("local:{}:{}:d{d}", self.model_id.trim(), self.dtype.as_str()),
            None => format!("local:{}:{}", self.model_id.trim(), self.dtype.as_str()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LocalEmbedStatus {
    pub ready: bool,
    pub model_key: String,
    pub dtype: LocalDtype,
    pub min_ram_mb: u32,
    pub reason: Option<String>,
    pub terms_notice: String,
}

/// Gemma/온디바이스 모델 옵트인 다운로드 고지 문구
pub const GEMMA_TERMS_NOTICE: &str = "Gemma Terms of Use에 동의하고 사용자가 직접 다운로드를 시작해야 온디바이스 모델이 설치됩니다 (기본 앱 설치 용량 불변).";

/// 모델별 쿼리/문서 Task Prefix 분리 (문서와 질의 벡터 공간이 섞이지 않도록 강제)
pub fn format_with_task_prefix(model_id: &str, task: EmbedTask, text: &str) -> String {
    let lower = model_id.to_ascii_lowercase();
    let trimmed = text.trim();
    if lower.contains("embeddinggemma") || lower.contains("gemma") {
        match task {
            EmbedTask::Query => format!("task: search result | query: {trimmed}"),
            EmbedTask::Document => format!("title: none | text: {trimmed}"),
        }
    } else if lower.contains("e5") || lower.contains("bge") {
        match task {
            EmbedTask::Query => format!("query: {trimmed}"),
            EmbedTask::Document => format!("passage: {trimmed}"),
        }
    } else {
        match task {
            EmbedTask::Query => format!("search_query: {trimmed}"),
            EmbedTask::Document => format!("search_document: {trimmed}"),
        }
    }
}

fn is_embedding_gemma(model_id: &str) -> bool {
    model_id.trim().to_ascii_lowercase().contains("embeddinggemma")
}

fn is_gemma_family(model_id: &str) -> bool {
    model_id.trim().to_ascii_lowercase().contains("gemma")
}

/// 온디바이스 로컬 모델 설정 검증.
/// - `fp16` 금지는 실제 NaN 이슈가 있는 EmbeddingGemma 계열에만 한정한다(일반 BGE/E5/Nomic 등은 fp16 허용).
/// - Gemma 약관 게이트도 Gemma 계열 모델에만 적용한다(오픈 라이선스 로컬 모델 차단 금지).
/// - `available_ram_mb == 0`이면 RAM 가드를 생략(데스크톱/사용자 재량).
pub fn validate_local_config(cfg: &LocalEmbedConfig) -> Result<()> {
    if cfg.model_id.trim().is_empty() {
        return Err(AppError::validation("로컬 임베딩 model_id가 비어 있습니다", None));
    }
    if cfg.dtype == LocalDtype::Fp16 && is_embedding_gemma(&cfg.model_id) {
        return Err(AppError::validation(
            "float16(fp16)은 EmbeddingGemma 계열에서 NaN 및 품질 저하가 발생하므로 금지됩니다 — bf16, fp32 또는 양자화(q8_0/q4_k_m)를 사용하세요",
            None,
        ));
    }
    if let Some(dim) = cfg.mrl_dim {
        if !(64..=4096).contains(&dim) {
            return Err(AppError::validation(format!("유효하지 않은 MRL 차원: {dim} (64~4096)"), None));
        }
    }
    let min_ram = cfg.dtype.min_required_ram_mb();
    if cfg.available_ram_mb > 0 && cfg.available_ram_mb < min_ram {
        return Err(AppError::validation(
            format!(
                "기기 메모리 상한({}MB)이 선택한 포맷({})의 최소 요구치({min_ram}MB)보다 부족합니다 — 외부 API 모드 또는 경량 양자화(q4_k_m)를 사용하세요",
                cfg.available_ram_mb,
                cfg.dtype.as_str()
            ),
            None,
        ));
    }
    if is_gemma_family(&cfg.model_id) && !cfg.terms_accepted {
        return Err(AppError::validation(GEMMA_TERMS_NOTICE, None));
    }
    match cfg.model_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => Err(AppError::validation(
            "온디바이스 모델이 아직 다운로드되지 않았습니다 — 설정에서 직접 다운로드 후 사용하세요",
            None,
        )),
        Some(p) if !PathBuf::from(p).exists() => Err(AppError::validation(format!("로컬 모델 파일을 찾을 수 없습니다: {p}"), None)),
        Some(_) => Ok(()),
    }
}

/// UI 표시용 상태 요약 (오류를 던지지 않고 준비 여부와 사유를 돌려준다)
pub fn inspect_local_status(cfg: &LocalEmbedConfig) -> LocalEmbedStatus {
    let reason = validate_local_config(cfg).err().map(|e| e.to_string());
    LocalEmbedStatus {
        ready: reason.is_none(),
        model_key: cfg.model_key(),
        dtype: cfg.dtype,
        min_ram_mb: cfg.dtype.min_required_ram_mb(),
        reason,
        terms_notice: GEMMA_TERMS_NOTICE.to_string(),
    }
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

/// 로더 초기화 시 고정 테스트 문장으로 NaN / Inf / 영벡터 / 유사도 역전을 검증하는 Sanity Check
pub fn run_sanity_check<F>(model_id: &str, mrl_dim: Option<u32>, mut infer: F) -> Result<()>
where
    F: FnMut(&[String]) -> Result<Vec<Vec<f32>>>,
{
    let inputs = vec![
        format_with_task_prefix(model_id, EmbedTask::Query, "민수의 고양이 치즈"),
        format_with_task_prefix(model_id, EmbedTask::Document, "민수는 치즈라는 이름의 고양이를 키운다"),
        format_with_task_prefix(model_id, EmbedTask::Document, "양자역학 슈뢰딩거 파동 방정식 행렬"),
    ];
    let mut vecs = infer(&inputs)?;
    if vecs.len() != 3 {
        return Err(AppError::internal(format!("Sanity check 출력 개수 불일치: {}", vecs.len())));
    }
    let expected_dim = mrl_dim.map(|d| d as usize);
    for (i, v) in vecs.iter_mut().enumerate() {
        if v.is_empty() {
            return Err(AppError::internal(format!("Sanity check 벡터[{i}]가 비어 있음")));
        }
        if let Some(dim) = expected_dim {
            if v.len() > dim {
                v.truncate(dim);
            } else if v.len() < dim {
                return Err(AppError::internal(format!("Sanity check 차원 부족: actual={}, expected={dim}", v.len())));
            }
        }
        if v.iter().any(|x| !x.is_finite()) {
            return Err(AppError::internal(format!("Sanity check 벡터[{i}]에서 NaN/Inf 감지됨 (정밀도 오류)")));
        }
        let norm_sq: f32 = v.iter().map(|x| x * x).sum();
        if norm_sq <= 1e-8 {
            return Err(AppError::internal(format!("Sanity check 벡터[{i}]가 영벡터임")));
        }
        l2_normalize(v);
    }
    let sim_pos = cosine(&vecs[0], &vecs[1]);
    let sim_neg = cosine(&vecs[0], &vecs[2]);
    if sim_pos <= sim_neg {
        return Err(AppError::internal(format!(
            "Sanity check 유사도 역전: related={sim_pos:.4} <= unrelated={sim_neg:.4}"
        )));
    }
    Ok(())
}

/// 임베딩 백엔드 공통 추상화 (`RemoteApi` vs `LocalRuntime`)
#[async_trait]
pub trait EmbeddingBackend: Send + Sync {
    fn model_key(&self) -> String;
    async fn embed(&self, inputs: &[String], task: EmbedTask, cancel: &CancellationToken) -> Result<Embeddings>;
}

/// 1차 기본 백엔드: 기존 `AiService::embed` (OpenAI / Gemini / Ollama / LM Studio 호환)
pub struct RemoteApiEmbeddingBackend {
    pub ai: Arc<AiService>,
    pub profile_id: String,
    pub model: String,
    pub dimensions: Option<u32>,
    pub cache_key: String,
}

#[async_trait]
impl EmbeddingBackend for RemoteApiEmbeddingBackend {
    fn model_key(&self) -> String {
        self.cache_key.clone()
    }

    async fn embed(&self, inputs: &[String], task: EmbedTask, cancel: &CancellationToken) -> Result<Embeddings> {
        let out = self
            .ai
            .embed(
                EmbedInput {
                    profile_id: self.profile_id.clone(),
                    model: self.model.clone(),
                    inputs: inputs.to_vec(),
                    task,
                    dimensions: self.dimensions,
                },
                cancel,
            )
            .await?;
        Ok(Embeddings {
            vectors: out.vectors,
            tokens: Some(out.input_tokens),
        })
    }
}

/// 온디바이스 로컬 추론 엔진 함수 타입 (ONNX/GGUF 런타임 또는 테스트 더블을 주입)
pub type LocalInferFn = Arc<dyn Fn(&[String]) -> Result<Vec<Vec<f32>>> + Send + Sync>;

/// 2차 온디바이스 로컬 임베딩 백엔드 (텍스트 전용·fp16 금지·Task Prefix 분리·Sanity Check 내장)
pub struct LocalRuntimeEmbeddingBackend {
    cfg: LocalEmbedConfig,
    infer: LocalInferFn,
}

impl LocalRuntimeEmbeddingBackend {
    /// 설정 검증 + Sanity Check 통과 후에만 인스턴스를 생성한다 (손상된 가중치/fp16 원천 차단).
    pub fn try_new(cfg: LocalEmbedConfig, infer: LocalInferFn) -> Result<Self> {
        validate_local_config(&cfg)?;
        run_sanity_check(&cfg.model_id, cfg.mrl_dim, |batch| (infer)(batch))?;
        Ok(Self { cfg, infer })
    }
}

#[async_trait]
impl EmbeddingBackend for LocalRuntimeEmbeddingBackend {
    fn model_key(&self) -> String {
        self.cfg.model_key()
    }

    async fn embed(&self, inputs: &[String], task: EmbedTask, cancel: &CancellationToken) -> Result<Embeddings> {
        if cancel.is_cancelled() {
            return Err(AppError::ai_provider(
                crate::error::ErrorCode::AiRequestCancelled,
                "로컬 임베딩이 취소되었습니다",
                false,
            ));
        }
        let prefixed: Vec<String> = inputs.iter().map(|s| format_with_task_prefix(&self.cfg.model_id, task, s)).collect();
        let mut vecs = (self.infer)(&prefixed)?;
        for v in &mut vecs {
            if let Some(dim) = self.cfg.mrl_dim.map(|d| d as usize) {
                if v.len() > dim {
                    v.truncate(dim);
                }
            }
            if v.iter().any(|x| !x.is_finite()) {
                return Err(AppError::internal("로컬 임베딩 출력에서 NaN/Inf가 감지되었습니다"));
            }
            l2_normalize(v);
        }
        Ok(Embeddings { vectors: vecs, tokens: None })
    }
}

/// 3모드(`EmbeddingMode`)별 실행 정책 요약 (추출 단순 모드 여부 + 임베딩 백엔드 종류)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModeResolution {
    pub use_local_embedding: bool,
    pub use_local_simple_extract: bool,
}

pub fn resolve_embedding_mode(mode: EmbeddingMode, local_simple_override: bool) -> ModeResolution {
    match mode {
        EmbeddingMode::LocalOnly => ModeResolution {
            use_local_embedding: true,
            use_local_simple_extract: true,
        },
        EmbeddingMode::RemoteApiOnly => ModeResolution {
            use_local_embedding: false,
            use_local_simple_extract: local_simple_override,
        },
        EmbeddingMode::LocalEmbedRemoteExtract => ModeResolution {
            use_local_embedding: true,
            use_local_simple_extract: local_simple_override,
        },
    }
}
