//! IPC handlers for model lists and prices.

use provider_core as p;
use story_core as s;
use tauri::State;

use super::phase1_commands::{provider_error, ready, required, track};
use super::*;

impl From<ModelPriceV1> for p::ModelPrice {
    fn from(x: ModelPriceV1) -> Self {
        Self {
            input: x.input,
            output: x.output,
            cache_read: x.cache_read,
            cache_write: x.cache_write,
            long: x.long.map(|l| p::LongPrice {
                above_tokens: l.above_tokens,
                input: l.input,
                output: l.output,
                cache_read: l.cache_read,
                cache_write: l.cache_write,
            }),
        }
    }
}
impl From<p::ModelPrice> for ModelPriceV1 {
    fn from(x: p::ModelPrice) -> Self {
        Self {
            input: x.input,
            output: x.output,
            cache_read: x.cache_read,
            cache_write: x.cache_write,
            long: x.long.map(|l| LongModelPriceV1 {
                above_tokens: l.above_tokens,
                input: l.input,
                output: l.output,
                cache_read: l.cache_read,
                cache_write: l.cache_write,
            }),
        }
    }
}

fn describe(profile: &p::ProviderProfile, model: p::ListedModel) -> CatalogModelV1 {
    let (price, source) = match (profile.prices.get(&model.id), profile.pricing(&model.id, s::now_ms()), model.price) {
        (Some(saved), ..) => (Some(*saved), PriceSourceV1::Saved),
        (_, Ok(known), _) => (Some(known.into()), PriceSourceV1::BuiltIn),
        (.., Some(offered)) => (Some(offered), PriceSourceV1::Offered),
        _ => (None, PriceSourceV1::Unknown),
    };
    CatalogModelV1 {
        id: model.id,
        context_tokens: model.context_tokens,
        max_output_tokens: model.max_output_tokens,
        price: price.map(Into::into),
        source,
    }
}

/// Asks the provider for its models. Not a paid call.
#[tauri::command]
#[specta::specta]
pub async fn provider_model_catalog_v1(state: State<'_, AppState>, profile_id: String) -> Result<Vec<CatalogModelV1>, IpcErrorV1> {
    let store = ready(&state)?;
    let (profile, models) = crate::generation::catalog(store, required(profile_id)?).await.map_err(|e| track(&state, e))?;
    // Models someone added by name, which the provider does not list.
    let added = profile
        .prices
        .keys()
        .filter(|id| !models.iter().any(|m| m.id == **id))
        .map(|id| p::ListedModel {
            id: id.clone(),
            ..Default::default()
        });
    let added: Vec<_> = added.collect();
    Ok(added.into_iter().chain(models).map(|m| describe(&profile, m)).collect())
}

/// What a call to one model would be budgeted with, without asking the provider.
#[tauri::command]
#[specta::specta]
pub async fn provider_model_price_v1(state: State<'_, AppState>, profile_id: String, model: String) -> Result<CatalogModelV1, IpcErrorV1> {
    let (id, model) = (required(profile_id)?, required(model)?);
    let (profile, _) = ready(&state)?
        .db
        .execute_read(move |tx| p::profile_metadata(tx, &id).map_err(provider_error))
        .await
        .map_err(|e| track(&state, e))?;
    Ok(describe(
        &profile,
        p::ListedModel {
            id: model,
            ..Default::default()
        },
    ))
}

/// Saves the price a model is budgeted with, or forgets it with `null`.
#[tauri::command]
#[specta::specta]
pub async fn provider_set_model_price_v1(
    state: State<'_, AppState>,
    profile_id: String,
    model: String,
    price: Option<ModelPriceV1>,
) -> Result<CatalogModelV1, IpcErrorV1> {
    let (id, model) = (required(profile_id)?, required(model)?);
    let store = ready(&state)?.operation().await;
    let profile = {
        let model = model.clone();
        store
            .db
            .execute_write(move |tx| {
                p::set_model_price(tx, &id, &model, price.map(Into::into)).map_err(provider_error)?;
                Ok(p::profile_metadata(tx, &id).map_err(provider_error)?.0)
            })
            .await
            .map_err(|e| track(&state, e))?
    };
    Ok(describe(
        &profile,
        p::ListedModel {
            id: model,
            ..Default::default()
        },
    ))
}
