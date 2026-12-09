-- 2-A-2 변경 추적 (CLAUDE.md, ADR-011)
-- 동기화 대상 테이블(ADR-011 표)에 updated_at(밀리초)을 둔다. 지우기 기록은 157.
-- 모든 쓰기가 updated_at을 갱신하도록 트리거로 보장한다: 코드가 updated_at을 직접 바꾸면 그 값을 두고(동기화 병합이 원래 시각을 쓸 수 있게),
-- 바꾸지 않으면 지금 시각으로. 예전 초 단위 값(< 1e11)은 밀리초로 맞춘다.
-- 새 동기화 대상 테이블을 만들면 같은 컬럼과 트리거를 붙이고 ADR-011 표에 적는다.

-- agent_definitions
CREATE TRIGGER agent_definitions_touch_insert AFTER INSERT ON agent_definitions FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE agent_definitions SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER agent_definitions_touch_update AFTER UPDATE ON agent_definitions FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE agent_definitions SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- api_profiles
CREATE TRIGGER api_profiles_touch_insert AFTER INSERT ON api_profiles FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE api_profiles SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER api_profiles_touch_update AFTER UPDATE ON api_profiles FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE api_profiles SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- audio_assets
CREATE TRIGGER audio_assets_touch_insert AFTER INSERT ON audio_assets FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE audio_assets SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER audio_assets_touch_update AFTER UPDATE ON audio_assets FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE audio_assets SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- background_assets
CREATE TRIGGER background_assets_touch_insert AFTER INSERT ON background_assets FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE background_assets SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER background_assets_touch_update AFTER UPDATE ON background_assets FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE background_assets SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- budget_limits
CREATE TRIGGER budget_limits_touch_insert AFTER INSERT ON budget_limits FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE budget_limits SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER budget_limits_touch_update AFTER UPDATE ON budget_limits FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE budget_limits SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- cg_assets
CREATE TRIGGER cg_assets_touch_insert AFTER INSERT ON cg_assets FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE cg_assets SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER cg_assets_touch_update AFTER UPDATE ON cg_assets FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE cg_assets SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- character_assets
CREATE TRIGGER character_assets_touch_insert AFTER INSERT ON character_assets FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE character_assets SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER character_assets_touch_update AFTER UPDATE ON character_assets FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE character_assets SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- character_images
CREATE TRIGGER character_images_touch_insert AFTER INSERT ON character_images FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE character_images SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER character_images_touch_update AFTER UPDATE ON character_images FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE character_images SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- character_worldinfo
CREATE TRIGGER character_worldinfo_touch_insert AFTER INSERT ON character_worldinfo FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE character_worldinfo SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER character_worldinfo_touch_update AFTER UPDATE ON character_worldinfo FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE character_worldinfo SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- characters
CREATE TRIGGER characters_touch_insert AFTER INSERT ON characters FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE characters SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER characters_touch_update AFTER UPDATE ON characters FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE characters SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- collection_messages
CREATE TRIGGER collection_messages_touch_insert AFTER INSERT ON collection_messages FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE collection_messages SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER collection_messages_touch_update AFTER UPDATE ON collection_messages FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE collection_messages SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- conv_settings
CREATE TRIGGER conv_settings_touch_insert AFTER INSERT ON conv_settings FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE conv_settings SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER conv_settings_touch_update AFTER UPDATE ON conv_settings FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE conv_settings SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- conversation_folders
CREATE TRIGGER conversation_folders_touch_insert AFTER INSERT ON conversation_folders FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE conversation_folders SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER conversation_folders_touch_update AFTER UPDATE ON conversation_folders FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE conversation_folders SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- conversations
CREATE TRIGGER conversations_touch_insert AFTER INSERT ON conversations FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE conversations SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER conversations_touch_update AFTER UPDATE ON conversations FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE conversations SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_assets
CREATE TRIGGER game_assets_touch_insert AFTER INSERT ON game_assets FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_assets SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_assets_touch_update AFTER UPDATE ON game_assets FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_assets SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_branches
CREATE TRIGGER game_branches_touch_insert AFTER INSERT ON game_branches FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_branches SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_branches_touch_update AFTER UPDATE ON game_branches FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_branches SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_character_spawn_locations
CREATE TRIGGER game_character_spawn_locations_touch_insert AFTER INSERT ON game_character_spawn_locations FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_character_spawn_locations SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_character_spawn_locations_touch_update AFTER UPDATE ON game_character_spawn_locations FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_character_spawn_locations SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_character_state_snapshots
CREATE TRIGGER game_character_state_snapshots_touch_insert AFTER INSERT ON game_character_state_snapshots FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_character_state_snapshots SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_character_state_snapshots_touch_update AFTER UPDATE ON game_character_state_snapshots FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_character_state_snapshots SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_character_worldinfo
CREATE TRIGGER game_character_worldinfo_touch_insert AFTER INSERT ON game_character_worldinfo FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_character_worldinfo SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_character_worldinfo_touch_update AFTER UPDATE ON game_character_worldinfo FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_character_worldinfo SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_characters
CREATE TRIGGER game_characters_touch_insert AFTER INSERT ON game_characters FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_characters SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_characters_touch_update AFTER UPDATE ON game_characters FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_characters SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_choices
CREATE TRIGGER game_choices_touch_insert AFTER INSERT ON game_choices FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_choices SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_choices_touch_update AFTER UPDATE ON game_choices FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_choices SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_conversation_participants
CREATE TRIGGER game_conversation_participants_touch_insert AFTER INSERT ON game_conversation_participants FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_conversation_participants SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_conversation_participants_touch_update AFTER UPDATE ON game_conversation_participants FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_conversation_participants SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_conversations
CREATE TRIGGER game_conversations_touch_insert AFTER INSERT ON game_conversations FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_conversations SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_conversations_touch_update AFTER UPDATE ON game_conversations FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_conversations SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_encounter_entries
CREATE TRIGGER game_encounter_entries_touch_insert AFTER INSERT ON game_encounter_entries FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_encounter_entries SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_encounter_entries_touch_update AFTER UPDATE ON game_encounter_entries FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_encounter_entries SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_encounter_tables
CREATE TRIGGER game_encounter_tables_touch_insert AFTER INSERT ON game_encounter_tables FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_encounter_tables SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_encounter_tables_touch_update AFTER UPDATE ON game_encounter_tables FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_encounter_tables SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_endings
CREATE TRIGGER game_endings_touch_insert AFTER INSERT ON game_endings FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_endings SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_endings_touch_update AFTER UPDATE ON game_endings FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_endings SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_event_character_pool
CREATE TRIGGER game_event_character_pool_touch_insert AFTER INSERT ON game_event_character_pool FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_event_character_pool SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_event_character_pool_touch_update AFTER UPDATE ON game_event_character_pool FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_event_character_pool SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_event_conditions
CREATE TRIGGER game_event_conditions_touch_insert AFTER INSERT ON game_event_conditions FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_event_conditions SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_event_conditions_touch_update AFTER UPDATE ON game_event_conditions FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_event_conditions SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_event_log
CREATE TRIGGER game_event_log_touch_insert AFTER INSERT ON game_event_log FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_event_log SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_event_log_touch_update AFTER UPDATE ON game_event_log FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_event_log SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_event_log_characters
CREATE TRIGGER game_event_log_characters_touch_insert AFTER INSERT ON game_event_log_characters FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_event_log_characters SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_event_log_characters_touch_update AFTER UPDATE ON game_event_log_characters FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_event_log_characters SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_events
CREATE TRIGGER game_events_touch_insert AFTER INSERT ON game_events FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_events SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_events_touch_update AFTER UPDATE ON game_events FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_events SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_interactables
CREATE TRIGGER game_interactables_touch_insert AFTER INSERT ON game_interactables FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_interactables SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_interactables_touch_update AFTER UPDATE ON game_interactables FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_interactables SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_items
CREATE TRIGGER game_items_touch_insert AFTER INSERT ON game_items FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_items SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_items_touch_update AFTER UPDATE ON game_items FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_items SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_journal
CREATE TRIGGER game_journal_touch_insert AFTER INSERT ON game_journal FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_journal SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_journal_touch_update AFTER UPDATE ON game_journal FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_journal SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_location_connections
CREATE TRIGGER game_location_connections_touch_insert AFTER INSERT ON game_location_connections FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_location_connections SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_location_connections_touch_update AFTER UPDATE ON game_location_connections FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_location_connections SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_locations
CREATE TRIGGER game_locations_touch_insert AFTER INSERT ON game_locations FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_locations SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_locations_touch_update AFTER UPDATE ON game_locations FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_locations SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_map_zones
CREATE TRIGGER game_map_zones_touch_insert AFTER INSERT ON game_map_zones FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_map_zones SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_map_zones_touch_update AFTER UPDATE ON game_map_zones FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_map_zones SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_maps
CREATE TRIGGER game_maps_touch_insert AFTER INSERT ON game_maps FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_maps SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_maps_touch_update AFTER UPDATE ON game_maps FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_maps SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_messages
CREATE TRIGGER game_messages_touch_insert AFTER INSERT ON game_messages FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_messages SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_messages_touch_update AFTER UPDATE ON game_messages FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_messages SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_player_sessions
CREATE TRIGGER game_player_sessions_touch_insert AFTER INSERT ON game_player_sessions FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_player_sessions SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_player_sessions_touch_update AFTER UPDATE ON game_player_sessions FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_player_sessions SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_projects
CREATE TRIGGER game_projects_touch_insert AFTER INSERT ON game_projects FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_projects SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_projects_touch_update AFTER UPDATE ON game_projects FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_projects SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_relationship_defs
CREATE TRIGGER game_relationship_defs_touch_insert AFTER INSERT ON game_relationship_defs FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_relationship_defs SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_relationship_defs_touch_update AFTER UPDATE ON game_relationship_defs FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_relationship_defs SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_relationship_snapshots
CREATE TRIGGER game_relationship_snapshots_touch_insert AFTER INSERT ON game_relationship_snapshots FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_relationship_snapshots SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_relationship_snapshots_touch_update AFTER UPDATE ON game_relationship_snapshots FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_relationship_snapshots SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_saves
CREATE TRIGGER game_saves_touch_insert AFTER INSERT ON game_saves FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_saves SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_saves_touch_update AFTER UPDATE ON game_saves FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_saves SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_scene_conversations
CREATE TRIGGER game_scene_conversations_touch_insert AFTER INSERT ON game_scene_conversations FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_scene_conversations SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_scene_conversations_touch_update AFTER UPDATE ON game_scene_conversations FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_scene_conversations SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_scenes
CREATE TRIGGER game_scenes_touch_insert AFTER INSERT ON game_scenes FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_scenes SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_scenes_touch_update AFTER UPDATE ON game_scenes FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_scenes SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_session_options
CREATE TRIGGER game_session_options_touch_insert AFTER INSERT ON game_session_options FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_session_options SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_session_options_touch_update AFTER UPDATE ON game_session_options FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_session_options SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_state_defs
CREATE TRIGGER game_state_defs_touch_insert AFTER INSERT ON game_state_defs FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_state_defs SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_state_defs_touch_update AFTER UPDATE ON game_state_defs FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_state_defs SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_story_plans
CREATE TRIGGER game_story_plans_touch_insert AFTER INSERT ON game_story_plans FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_story_plans SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_story_plans_touch_update AFTER UPDATE ON game_story_plans FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_story_plans SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_time_periods
CREATE TRIGGER game_time_periods_touch_insert AFTER INSERT ON game_time_periods FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_time_periods SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_time_periods_touch_update AFTER UPDATE ON game_time_periods FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_time_periods SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_weather_pool_entries
CREATE TRIGGER game_weather_pool_entries_touch_insert AFTER INSERT ON game_weather_pool_entries FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_weather_pool_entries SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_weather_pool_entries_touch_update AFTER UPDATE ON game_weather_pool_entries FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_weather_pool_entries SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_weather_pools
CREATE TRIGGER game_weather_pools_touch_insert AFTER INSERT ON game_weather_pools FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_weather_pools SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_weather_pools_touch_update AFTER UPDATE ON game_weather_pools FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_weather_pools SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_weather_transitions
CREATE TRIGGER game_weather_transitions_touch_insert AFTER INSERT ON game_weather_transitions FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_weather_transitions SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_weather_transitions_touch_update AFTER UPDATE ON game_weather_transitions FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_weather_transitions SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_weather_types
CREATE TRIGGER game_weather_types_touch_insert AFTER INSERT ON game_weather_types FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_weather_types SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_weather_types_touch_update AFTER UPDATE ON game_weather_types FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_weather_types SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- game_worldinfo
CREATE TRIGGER game_worldinfo_touch_insert AFTER INSERT ON game_worldinfo FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE game_worldinfo SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER game_worldinfo_touch_update AFTER UPDATE ON game_worldinfo FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE game_worldinfo SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- memory_settings
CREATE TRIGGER memory_settings_touch_insert AFTER INSERT ON memory_settings FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE memory_settings SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER memory_settings_touch_update AFTER UPDATE ON memory_settings FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE memory_settings SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- message_bookmarks
CREATE TRIGGER message_bookmarks_touch_insert AFTER INSERT ON message_bookmarks FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE message_bookmarks SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER message_bookmarks_touch_update AFTER UPDATE ON message_bookmarks FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE message_bookmarks SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- message_collections
CREATE TRIGGER message_collections_touch_insert AFTER INSERT ON message_collections FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE message_collections SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER message_collections_touch_update AFTER UPDATE ON message_collections FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE message_collections SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- message_tag_relations
CREATE TRIGGER message_tag_relations_touch_insert AFTER INSERT ON message_tag_relations FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE message_tag_relations SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER message_tag_relations_touch_update AFTER UPDATE ON message_tag_relations FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE message_tag_relations SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- message_tags
CREATE TRIGGER message_tags_touch_insert AFTER INSERT ON message_tags FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE message_tags SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER message_tags_touch_update AFTER UPDATE ON message_tags FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE message_tags SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- messages
CREATE TRIGGER messages_touch_insert AFTER INSERT ON messages FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE messages SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER messages_touch_update AFTER UPDATE ON messages FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE messages SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- model_prices
CREATE TRIGGER model_prices_touch_insert AFTER INSERT ON model_prices FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE model_prices SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER model_prices_touch_update AFTER UPDATE ON model_prices FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE model_prices SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- persona_worldinfo
CREATE TRIGGER persona_worldinfo_touch_insert AFTER INSERT ON persona_worldinfo FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE persona_worldinfo SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER persona_worldinfo_touch_update AFTER UPDATE ON persona_worldinfo FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE persona_worldinfo SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- personas
CREATE TRIGGER personas_touch_insert AFTER INSERT ON personas FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE personas SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER personas_touch_update AFTER UPDATE ON personas FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE personas SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- phone_links
CREATE TRIGGER phone_links_touch_insert AFTER INSERT ON phone_links FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE phone_links SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER phone_links_touch_update AFTER UPDATE ON phone_links FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE phone_links SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;


-- prompt_blocks
CREATE TRIGGER prompt_blocks_touch_insert AFTER INSERT ON prompt_blocks FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE prompt_blocks SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER prompt_blocks_touch_update AFTER UPDATE ON prompt_blocks FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE prompt_blocks SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- prompt_presets
CREATE TRIGGER prompt_presets_touch_insert AFTER INSERT ON prompt_presets FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE prompt_presets SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER prompt_presets_touch_update AFTER UPDATE ON prompt_presets FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE prompt_presets SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- regex_scripts
CREATE TRIGGER regex_scripts_touch_insert AFTER INSERT ON regex_scripts FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE regex_scripts SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER regex_scripts_touch_update AFTER UPDATE ON regex_scripts FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE regex_scripts SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- worldinfo_books
CREATE TRIGGER worldinfo_books_touch_insert AFTER INSERT ON worldinfo_books FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE worldinfo_books SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER worldinfo_books_touch_update AFTER UPDATE ON worldinfo_books FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE worldinfo_books SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- worldinfo_entries
CREATE TRIGGER worldinfo_entries_touch_insert AFTER INSERT ON worldinfo_entries FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE worldinfo_entries SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER worldinfo_entries_touch_update AFTER UPDATE ON worldinfo_entries FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE worldinfo_entries SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- 뒤에 생긴 표 (빠른 답장 140, 등장인물 그림 014, 폰 스케줄 122, SNS 125, 약속 127)
CREATE TRIGGER quick_reply_sets_touch_insert AFTER INSERT ON quick_reply_sets FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE quick_reply_sets SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER quick_reply_sets_touch_update AFTER UPDATE ON quick_reply_sets FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE quick_reply_sets SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER phone_schedules_touch_insert AFTER INSERT ON phone_schedules FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE phone_schedules SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER phone_schedules_touch_update AFTER UPDATE ON phone_schedules FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE phone_schedules SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER sns_posts_touch_insert AFTER INSERT ON sns_posts FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE sns_posts SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER sns_posts_touch_update AFTER UPDATE ON sns_posts FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE sns_posts SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER sns_comments_touch_insert AFTER INSERT ON sns_comments FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE sns_comments SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER sns_comments_touch_update AFTER UPDATE ON sns_comments FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE sns_comments SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER appointments_touch_insert AFTER INSERT ON appointments FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE appointments SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER appointments_touch_update AFTER UPDATE ON appointments FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE appointments SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER chat_phone_contacts_touch_insert AFTER INSERT ON chat_phone_contacts FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE chat_phone_contacts SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER chat_phone_contacts_touch_update AFTER UPDATE ON chat_phone_contacts FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE chat_phone_contacts SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER cast_members_touch_insert AFTER INSERT ON cast_members FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE cast_members SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER cast_members_touch_update AFTER UPDATE ON cast_members FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE cast_members SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER conversation_cast_off_touch_insert AFTER INSERT ON conversation_cast_off FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE conversation_cast_off SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER conversation_cast_off_touch_update AFTER UPDATE ON conversation_cast_off FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE conversation_cast_off SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
