use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Result, Store};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ProviderProfile {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub base_url: Option<String>,
    pub model: String,
    pub is_default: bool,
    #[specta(type = specta_typescript::Unknown)]
    pub meta: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginSetting {
    pub id: String,
    pub enabled: bool,
}

impl Store {
    pub fn app_setting(&self) -> Result<Option<Value>> {
        Ok(self.0.query_row("SELECT data FROM app_setting WHERE id=1", [], |row| row.get(0)).optional()?)
    }

    pub fn set_app_setting(&mut self, data: &Value) -> Result<()> {
        self.0.execute(
            "INSERT INTO app_setting(id,data) VALUES(1,?)
             ON CONFLICT(id) DO UPDATE SET data=excluded.data",
            [data],
        )?;
        Ok(())
    }

    pub fn prompt_overrides(&self) -> Result<std::collections::HashMap<String, String>> {
        let mut stmt = self
            .0
            .prepare("SELECT key,value FROM plugin_setting WHERE plugin='memory' AND key LIKE 'prompt.%'")?;
        let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
        let mut values = std::collections::HashMap::<String, String>::new();
        for row in rows {
            let (key, value) = row?;
            values.insert(key.trim_start_matches("prompt.").to_owned(), value);
        }
        Ok(values)
    }

    pub fn set_prompt_override(&mut self, key: &str, value: &str) -> Result<()> {
        self.set_plugin_setting("memory", &format!("prompt.{key}"), value)
    }

    pub fn reset_prompt_override(&mut self, key: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM plugin_setting WHERE plugin='memory' AND key=?", [format!("prompt.{key}")])?;
        Ok(())
    }

    pub fn plugin_setting(&self, plugin: &str, key: &str) -> Result<Option<String>> {
        Ok(self
            .0
            .query_row("SELECT value FROM plugin_setting WHERE plugin=? AND key=?", params![plugin, key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    pub fn set_plugin_setting(&mut self, plugin: &str, key: &str, value: &str) -> Result<()> {
        self.0.execute(
            "INSERT INTO plugin_setting(plugin,key,value) VALUES(?,?,?) ON CONFLICT(plugin,key) DO UPDATE SET value=excluded.value",
            params![plugin, key, value],
        )?;
        Ok(())
    }

    pub fn plugin_enabled(&self, id: &str) -> Result<bool> {
        Ok(self
            .0
            .query_row("SELECT enabled FROM plugin WHERE id=?", [id], |row| row.get(0))
            .optional()?
            .unwrap_or(false))
    }
    pub fn save_profile(&mut self, profile: &ProviderProfile) -> Result<()> {
        if contains_secret(&profile.meta) {
            return Err(crate::Error::SecretInProfile);
        }
        let tx = self.0.transaction()?;
        if profile.is_default {
            tx.execute("UPDATE provider_profile SET is_default = 0", [])?;
        }
        tx.execute(
            "INSERT INTO provider_profile(id, name, provider, base_url, model, is_default, meta)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, provider=excluded.provider,
               base_url=excluded.base_url, model=excluded.model, is_default=excluded.is_default, meta=excluded.meta",
            params![
                profile.id,
                profile.name,
                profile.provider,
                profile.base_url,
                profile.model,
                profile.is_default,
                profile.meta
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_profile(&mut self, id: &str) -> Result<()> {
        self.0.execute("DELETE FROM provider_profile WHERE id = ?", [id])?;
        Ok(())
    }

    pub fn list_profiles(&self) -> Result<Vec<ProviderProfile>> {
        let mut stmt = self
            .0
            .prepare("SELECT id, name, provider, base_url, model, is_default, meta FROM provider_profile ORDER BY is_default DESC, name, id")?;
        let profiles = stmt
            .query_map([], |row| {
                Ok(ProviderProfile {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    provider: row.get(2)?,
                    base_url: row.get(3)?,
                    model: row.get(4)?,
                    is_default: row.get(5)?,
                    meta: row.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(profiles)
    }

    pub fn profile(&self, id: &str) -> Result<Option<ProviderProfile>> {
        Ok(self
            .0
            .query_row(
                "SELECT id, name, provider, base_url, model, is_default, meta FROM provider_profile WHERE id = ?",
                [id],
                |row| {
                    Ok(ProviderProfile {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        provider: row.get(2)?,
                        base_url: row.get(3)?,
                        model: row.get(4)?,
                        is_default: row.get(5)?,
                        meta: row.get(6)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn plugins(&self) -> Result<Vec<PluginSetting>> {
        let mut stmt = self.0.prepare("SELECT id, enabled FROM plugin ORDER BY id")?;
        let plugins = stmt
            .query_map([], |row| {
                Ok(PluginSetting {
                    id: row.get(0)?,
                    enabled: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(plugins)
    }

    pub fn set_plugin_enabled(&mut self, id: &str, enabled: bool) -> Result<()> {
        let changed = self.0.execute("UPDATE plugin SET enabled = ? WHERE id = ?", params![enabled, id])?;
        if changed == 0 {
            return Err(crate::Error::UnknownPlugin);
        }
        Ok(())
    }
}

fn contains_secret(value: &Value) -> bool {
    match value {
        Value::Object(fields) => fields.iter().any(|(key, value)| {
            let normalized = key.to_ascii_lowercase().replace(['_', '-', ' '], "");
            ["apikey", "secret", "password", "token", "credential", "authorization"]
                .iter()
                .any(|needle| normalized.contains(needle))
                || contains_secret(value)
        }),
        Value::Array(items) => items.iter().any(contains_secret),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BudgetLimits;
    use serde_json::json;

    #[test]
    fn profiles_secrets_stay_out_of_db_and_default_is_unique() -> Result<()> {
        let mut store = Store::in_memory()?;
        let profile = |id: &str, is_default| ProviderProfile {
            id: id.into(),
            name: id.into(),
            provider: "openai".into(),
            base_url: None,
            model: "gpt-test".into(),
            is_default,
            meta: json!({"temperature": 0.7}),
        };
        store.save_profile(&profile("one", true))?;
        let mut secret = profile("secret", false);
        secret.meta = json!({"auth": {"api_key": "never persist"}});
        assert!(store.save_profile(&secret).is_err());
        store.save_profile(&profile("two", true))?;
        let profiles = store.list_profiles()?;
        assert!(!profiles.iter().find(|p| p.id == "one").unwrap().is_default);
        assert!(profiles.iter().find(|p| p.id == "two").unwrap().is_default);
        let schema: String = store
            .0
            .query_row("SELECT sql FROM sqlite_master WHERE name = 'provider_profile'", [], |row| row.get(0))?;
        assert!(!schema.contains("api_key"));
        store.delete_profile("one")?;
        assert!(store.profile("one")?.is_none());
        assert_eq!(store.budget_limits()?, BudgetLimits::default());
        Ok(())
    }

    #[test]
    fn plugins_start_disabled_and_only_known_rows_can_change() -> Result<()> {
        let mut store = Store::in_memory()?;
        assert!(store.plugins()?.iter().all(|p| !p.enabled));
        store.set_plugin_enabled("phone", true)?;
        assert!(store.plugins()?.iter().find(|p| p.id == "phone").unwrap().enabled);
        assert!(store.set_plugin_enabled("unknown", true).is_err());
        Ok(())
    }
}
