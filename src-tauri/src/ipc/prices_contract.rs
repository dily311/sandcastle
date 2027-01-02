//! Model lists with prices, and prices saved on a profile.

use serde::{Deserialize, Serialize};
use specta::Type;

/// Micro-USD per million tokens. Unknown cache prices count as plain input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ModelPriceV1 {
    pub input: u32,
    pub output: u32,
    pub cache_read: Option<u32>,
    pub cache_write: Option<u32>,
    pub long: Option<LongModelPriceV1>,
}
/// Replaces the whole price for a prompt above `above_tokens`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LongModelPriceV1 {
    pub above_tokens: u32,
    pub input: u32,
    pub output: u32,
    pub cache_read: Option<u32>,
    pub cache_write: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PriceSourceV1 {
    /// Saved on the profile. Used for calls.
    Saved,
    /// Known to the app. Used for calls.
    BuiltIn,
    /// Told by the provider. Save it before the model can be called.
    Offered,
    /// Nobody knows it. The person must enter it before the model can be called.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CatalogModelV1 {
    pub id: String,
    pub context_tokens: Option<u32>,
    pub max_output_tokens: Option<u32>,
    pub price: Option<ModelPriceV1>,
    pub source: PriceSourceV1,
}
