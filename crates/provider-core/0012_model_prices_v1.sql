-- Prices of models the built-in list does not know. Local to this device, like the keys.
CREATE TABLE model_prices (
    profile_id TEXT NOT NULL REFERENCES provider_profiles(id) ON DELETE CASCADE,
    model TEXT NOT NULL CHECK (length(trim(model)) > 0),
    price_json TEXT NOT NULL CHECK (json_valid(price_json)),
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (profile_id, model)
) WITHOUT ROWID;
