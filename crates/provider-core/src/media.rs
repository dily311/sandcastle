//! Speech and pictures. One request, one finished file, no retry.

use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const NOVELAI_API: &str = "https://text.novelai.net";
const NOVELAI_IMAGE: &str = "https://image.novelai.net";
const MAX_MEDIA_BODY_BYTES: usize = 48 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(180);
/// Gemini bills sound at 25 tokens a second, and people speak at least three characters in one.
const SPEECH_TOKENS_PER_CHAR: u32 = 9;
const IMAGE_TOKENS: u32 = 2_600;

#[derive(Debug, Clone, Default)]
pub struct SpeechRequest {
    pub model: String,
    pub text: String,
    /// Gemini voice name, or any seed text for NovelAI.
    pub voice: String,
}
#[derive(Debug, Clone, Default)]
pub struct ImageRequest {
    pub model: String,
    pub prompt: String,
    pub negative: String,
    pub width: u32,
    pub height: u32,
    pub seed: u32,
}
#[derive(Debug)]
pub struct Media {
    /// NovelAI sends pictures inside a ZIP. The caller unpacks it.
    pub bytes: Vec<u8>,
    pub usage: Option<Usage>,
}
pub type MediaResult = std::result::Result<Media, ProviderCallError>;

/// The most a request can cost, before it is sent.
pub fn estimate_speech(pricing: &Pricing, request: &SpeechRequest) -> Result<i64> {
    let chars =
        u32::try_from(request.text.chars().count()).map_err(|_| ProviderError::Validation)?;
    pricing.estimate_reservation(
        0,
        chars.saturating_mul(4),
        chars
            .saturating_mul(SPEECH_TOKENS_PER_CHAR)
            .saturating_add(200),
    )
}
pub fn estimate_image(pricing: &Pricing, request: &ImageRequest) -> Result<i64> {
    let chars =
        u32::try_from(request.prompt.chars().count()).map_err(|_| ProviderError::Validation)?;
    pricing.estimate_reservation(0, chars.saturating_mul(4), IMAGE_TOKENS)
}

/// The closest ratio Gemini accepts.
fn aspect_ratio(width: u32, height: u32) -> &'static str {
    let wanted = f64::from(width.max(1)) / f64::from(height.max(1));
    [
        ("9:16", 9.0 / 16.0),
        ("2:3", 2.0 / 3.0),
        ("3:4", 0.75),
        ("1:1", 1.0),
        ("4:3", 4.0 / 3.0),
        ("3:2", 1.5),
        ("16:9", 16.0 / 9.0),
    ]
    .into_iter()
    .min_by(|a, b| {
        (a.1 / wanted)
            .ln()
            .abs()
            .total_cmp(&(b.1 / wanted).ln().abs())
    })
    .map_or("1:1", |(name, _)| name)
}
fn gemini_speech(r: &SpeechRequest) -> Value {
    json!({
        "contents":[{"role":"user","parts":[{"text":r.text}]}],
        "generationConfig":{
            "responseModalities":["AUDIO"],
            "speechConfig":{"voiceConfig":{"prebuiltVoiceConfig":{"voiceName":r.voice}}}
        }
    })
}
fn gemini_image(r: &ImageRequest) -> Value {
    let prompt = match r.negative.trim() {
        "" => r.prompt.clone(),
        negative => format!("{}\n\nAvoid: {negative}", r.prompt),
    };
    json!({
        "contents":[{"role":"user","parts":[{"text":prompt}]}],
        "generationConfig":{
            "responseModalities":["IMAGE"],
            "imageConfig":{"aspectRatio":aspect_ratio(r.width, r.height)}
        }
    })
}
fn novelai_image(r: &ImageRequest) -> Value {
    let caption = |text: &str| json!({"base_caption":text,"char_captions":[]});
    json!({
        "action":"generate",
        "model":r.model,
        "input":r.prompt,
        "parameters":{
            "params_version":3,
            "width":r.width,
            "height":r.height,
            "scale":5,
            "sampler":"k_euler_ancestral",
            "steps":28,
            "seed":r.seed,
            "n_samples":1,
            "ucPreset":0,
            "qualityToggle":true,
            "noise_schedule":"karras",
            "negative_prompt":r.negative,
            "v4_prompt":{"caption":caption(&r.prompt),"use_coords":false,"use_order":true},
            "v4_negative_prompt":{"caption":caption(&r.negative),"legacy_uc":false}
        }
    })
}

/// Raw 16-bit mono samples need a header before anything can play them.
fn wav(samples: &[u8], rate: u32) -> Vec<u8> {
    let size = samples.len() as u32;
    let mut out = Vec::with_capacity(samples.len() + 44);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&size.saturating_add(36).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&rate.saturating_mul(2).to_le_bytes());
    out.extend_from_slice(b"\x02\0\x10\0data");
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(samples);
    out
}

/// The last inline file. Earlier ones are drafts from the model's thinking.
fn gemini_media(body: &[u8]) -> Result<Media> {
    let v: Value = serde_json::from_slice(body).map_err(|_| ProviderError::Stream)?;
    let part = v["candidates"][0]["content"]["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .rfind(|p| p["thought"] != true && p["inlineData"]["data"].is_string())
        .ok_or(ProviderError::Stream)?;
    let data = &part["inlineData"];
    let mut bytes = STANDARD
        .decode(data["data"].as_str().unwrap_or_default())
        .map_err(|_| ProviderError::Stream)?;
    let mime = data["mimeType"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if mime.starts_with("audio/l16") || mime.contains("pcm") {
        let rate = mime
            .split("rate=")
            .nth(1)
            .and_then(|r| r.split(';').next()?.trim().parse().ok());
        bytes = wav(&bytes, rate.unwrap_or(24_000));
    }
    let meta = &v["usageMetadata"];
    let usage = match (
        wire::count(meta, "promptTokenCount")?,
        wire::count(meta, "candidatesTokenCount")?,
    ) {
        (Some(input_tokens), Some(output)) => Some(Usage {
            input_tokens,
            output_tokens: output
                .saturating_add(wire::count(meta, "thoughtsTokenCount")?.unwrap_or(0)),
            ..Default::default()
        }),
        _ => None,
    };
    Ok(Media { bytes, usage })
}

async fn send(
    request: reqwest::RequestBuilder,
    cancel: &CancellationToken,
) -> std::result::Result<Vec<u8>, ProviderCallError> {
    let read = async {
        let mut res = request
            .timeout(TIMEOUT)
            .send()
            .await
            .map_err(|_| ProviderCallError::uncertain(ProviderError::Http))?;
        if !res.status().is_success() {
            return Err(match res.status().as_u16() {
                400..=404 => ProviderCallError::unbilled(ProviderError::Http),
                _ => ProviderCallError::uncertain(ProviderError::Http),
            });
        }
        let mut body = vec![];
        while let Some(chunk) = res
            .chunk()
            .await
            .map_err(|_| ProviderCallError::uncertain(ProviderError::Stream))?
        {
            if body.len().saturating_add(chunk.len()) > MAX_MEDIA_BODY_BYTES {
                return Err(ProviderCallError::uncertain(ProviderError::Stream));
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    };
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(ProviderCallError::uncertain(ProviderError::Cancelled)),
        result = read => result,
    }
}

pub enum MediaClient {
    Studio(String),
    Vertex(VertexGeminiAdapter),
    NovelAi(String),
}
impl MediaClient {
    async fn gemini(&self, model: &str, body: Value, cancel: &CancellationToken) -> MediaResult {
        let plain = !model.is_empty()
            && model
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b));
        if !plain {
            return Err(ProviderCallError::unbilled(ProviderError::Validation));
        }
        let request = match self {
            Self::Studio(key) => {
                let mut header = reqwest::header::HeaderValue::from_str(key)
                    .map_err(|_| ProviderCallError::unbilled(ProviderError::Auth))?;
                header.set_sensitive(true);
                client()?
                    .post(format!(
                        "{}/v1beta/models/{model}:generateContent",
                        wire::STUDIO
                    ))
                    .header("x-goog-api-key", header)
            }
            Self::Vertex(adapter) => adapter
                .model_request(model, "generateContent", cancel)
                .await
                .map_err(ProviderCallError::unbilled)?,
            Self::NovelAi(_) => return Err(ProviderCallError::unbilled(ProviderError::Validation)),
        };
        gemini_media(&send(request.json(&body), cancel).await?)
            .map_err(ProviderCallError::uncertain)
    }
    pub async fn speech(&self, r: &SpeechRequest, cancel: &CancellationToken) -> MediaResult {
        let Self::NovelAi(key) = self else {
            return self.gemini(&r.model, gemini_speech(r), cancel).await;
        };
        let request = client()?
            .post(format!("{NOVELAI_API}/ai/generate-voice"))
            .bearer_auth(key)
            .json(&json!({"text":r.text,"seed":r.voice,"voice":-1,"opus":false,"version":r.model}));
        let bytes = send(request, cancel).await?;
        Ok(Media { bytes, usage: None })
    }
    pub async fn image(&self, r: &ImageRequest, cancel: &CancellationToken) -> MediaResult {
        let Self::NovelAi(key) = self else {
            return self.gemini(&r.model, gemini_image(r), cancel).await;
        };
        let request = client()?
            .post(format!("{NOVELAI_IMAGE}/ai/generate-image"))
            .bearer_auth(key)
            .json(&novelai_image(r));
        let bytes = send(request, cancel).await?;
        Ok(Media { bytes, usage: None })
    }
}
fn client() -> std::result::Result<reqwest::Client, ProviderCallError> {
    wire::builder()
        .build()
        .map_err(|_| ProviderCallError::unbilled(ProviderError::Http))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gemini_answers_become_playable_files_with_usage() {
        let answer = |mime: &str, data: &[u8]| {
            json!({"candidates":[{"content":{"parts":[
                {"thought":true,"inlineData":{"mimeType":mime,"data":STANDARD.encode(b"draft")}},
                {"text":"here"},
                {"inlineData":{"mimeType":mime,"data":STANDARD.encode(data)}}]}}],
                "usageMetadata":{"promptTokenCount":12,"candidatesTokenCount":100,"thoughtsTokenCount":3}})
            .to_string()
        };
        let got = gemini_media(answer("audio/L16;codec=pcm;rate=16000", &[1, 2, 3, 4]).as_bytes())
            .unwrap();
        assert_eq!(
            (&got.bytes[..4], &got.bytes[8..16], got.bytes.len()),
            (&b"RIFF"[..], &b"WAVEfmt "[..], 48)
        );
        assert_eq!(
            u32::from_le_bytes(got.bytes[24..28].try_into().unwrap()),
            16_000
        );
        assert_eq!(&got.bytes[36..40], b"data");
        let usage = got.usage.unwrap();
        assert_eq!((usage.input_tokens, usage.output_tokens), (12, 103));
        assert_eq!(
            gemini_media(answer("image/png", b"png").as_bytes())
                .unwrap()
                .bytes,
            b"png"
        );
        for refused in [
            json!({"candidates":[{"finishReason":"SAFETY"}]}),
            json!({"promptFeedback":{}}),
        ] {
            assert!(gemini_media(refused.to_string().as_bytes()).is_err());
        }
    }

    #[test]
    fn sizes_map_to_the_nearest_ratio() {
        assert_eq!(aspect_ratio(832, 1216), "2:3");
        assert_eq!(aspect_ratio(1024, 1024), "1:1");
        assert_eq!(aspect_ratio(1920, 1080), "16:9");
    }

    #[test]
    fn media_models_have_prices_and_reservations_cover_real_calls() {
        let now = 1_797_900_000_000;
        let speech = Pricing::resolve("gemini", "gemini-3.8-flash-tts", "", now).unwrap();
        // A real call: 14 characters, 12 tokens in, 103 out.
        let request = SpeechRequest {
            text: "안녕, 다시 만나서 반가워.".into(),
            ..Default::default()
        };
        let real = speech
            .settle(&Usage {
                input_tokens: 12,
                output_tokens: 103,
                ..Default::default()
            })
            .unwrap();
        assert!(estimate_speech(&speech, &request).unwrap() >= real);
        let image = Pricing::resolve("vertex", "gemini-3.1-flash-image", "global", now).unwrap();
        assert!(estimate_image(&image, &ImageRequest::default()).unwrap() >= 67_200);
        assert_eq!(
            Pricing::resolve("novelai", "v2", "", now).unwrap(),
            Pricing::default()
        );
        assert!(Pricing::resolve("gemini", "gemini-9-image", "", now).is_err());
    }
}
