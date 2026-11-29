//! Durable mutable per-conversation inference controls.
//!
//! This is deliberately separate from the append-only conversation journal: the journal owns
//! authored/observed conversation history, while these values are user-editable preferences.
//! Writes are atomic and the file is intended to be included in local archive backups.

use chatarium_core::LocalConversationId;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

const SCHEMA: &str = "chatarium-local-inference-settings";
const VERSION: u64 = 1;
const MAX_MODEL_BYTES: usize = 512;
pub const DEFAULT_SLOW_WARNING_SECONDS: u32 = 12;
pub const MIN_SLOW_WARNING_SECONDS: u32 = 3;
pub const MAX_SLOW_WARNING_SECONDS: u32 = 120;
pub const DEFAULT_READ_RETRY_ATTEMPTS: u8 = 3;
pub const MIN_READ_RETRY_ATTEMPTS: u8 = 1;
pub const MAX_READ_RETRY_ATTEMPTS: u8 = 3;
const MAX_TEXT_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationInferenceSettings {
    pub model: Option<String>,
    pub instructions: String,
    pub developer_context: String,
    pub mcp_enabled: bool,
    pub slow_warning_seconds: u32,
}

impl Default for ConversationInferenceSettings {
    fn default() -> Self {
        Self {
            model: None,
            instructions: String::new(),
            developer_context: String::new(),
            mcp_enabled: false,
            slow_warning_seconds: DEFAULT_SLOW_WARNING_SECONDS,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InferenceSettingsStore {
    entries: BTreeMap<String, ConversationInferenceSettings>,
    explicit_mcp_preferences: BTreeSet<String>,
    read_retry_attempts: u8,
    // Explicitly saved instruction text, keyed by the exact saved project folder.
    project_instructions: BTreeMap<String, String>,
}

impl Default for InferenceSettingsStore {
    fn default() -> Self {
        Self {
            entries: BTreeMap::new(),
            explicit_mcp_preferences: BTreeSet::new(),
            read_retry_attempts: DEFAULT_READ_RETRY_ATTEMPTS,
            project_instructions: BTreeMap::new(),
        }
    }
}

impl InferenceSettingsStore {
    pub fn load(path: &Path) -> Result<Self, String> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let bytes = fs::read(path).map_err(|error| {
            format!(
                "failed to read inference settings {}: {error}",
                path.display()
            )
        })?;
        let value: Value = serde_json::from_slice(&bytes)
            .map_err(|error| format!("invalid inference settings JSON: {error}"))?;
        if value.get("schema").and_then(Value::as_str) != Some(SCHEMA)
            || value.get("version").and_then(Value::as_u64) != Some(VERSION)
        {
            return Err("unsupported local inference settings schema".to_owned());
        }
        let read_retry_attempts = match value.get("read_retry_attempts") {
            None => DEFAULT_READ_RETRY_ATTEMPTS,
            Some(value) => value
                .as_u64()
                .and_then(|attempts| u8::try_from(attempts).ok())
                .filter(|attempts| {
                    (MIN_READ_RETRY_ATTEMPTS..=MAX_READ_RETRY_ATTEMPTS).contains(attempts)
                })
                .ok_or_else(|| "invalid read-only model retry attempt limit".to_owned())?,
        };
        let conversations = value
            .get("conversations")
            .and_then(Value::as_object)
            .ok_or_else(|| "local inference settings conversations missing".to_owned())?;
        let mut entries = BTreeMap::new();
        let mut explicit_mcp_preferences = BTreeSet::new();
        for (conversation_id, raw) in conversations {
            let object = raw
                .as_object()
                .ok_or_else(|| format!("settings for {conversation_id} are not an object"))?;
            let model = object
                .get("model")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let instructions = object
                .get("instructions")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let developer_context = object
                .get("developer_context")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            if object
                .get("mcp_activation_explicit")
                .and_then(Value::as_bool)
                == Some(true)
            {
                explicit_mcp_preferences.insert(conversation_id.clone());
            }
            // Earlier releases persisted an implicit default-off value.
            let mcp_enabled = object
                .get("mcp_enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            // Preserve compatibility with existing version 1 settings.
            let slow_warning_seconds = match object.get("slow_warning_seconds") {
                None => DEFAULT_SLOW_WARNING_SECONDS,
                Some(value) => value
                    .as_u64()
                    .and_then(|seconds| u32::try_from(seconds).ok())
                    .ok_or_else(|| "invalid slow response warning setting".to_owned())?,
            };
            validate(&ConversationInferenceSettings {
                model: model.clone(),
                instructions: instructions.clone(),
                developer_context: developer_context.clone(),
                mcp_enabled,
                slow_warning_seconds,
            })?;
            entries.insert(
                conversation_id.clone(),
                ConversationInferenceSettings {
                    model,
                    instructions,
                    developer_context,
                    mcp_enabled,
                    slow_warning_seconds,
                },
            );
        }
        let mut project_instructions = BTreeMap::new();
        if let Some(raw) = value.get("project_instructions") {
            let projects = raw
                .as_object()
                .ok_or_else(|| "invalid project instructions map".to_owned())?;
            for (folder, text) in projects {
                let text = text
                    .as_str()
                    .ok_or_else(|| "invalid project instruction text".to_owned())?;
                validate_project_instructions(folder, text)?;
                project_instructions.insert(folder.clone(), text.to_owned());
            }
        }
        Ok(Self {
            entries,
            explicit_mcp_preferences,
            read_retry_attempts,
            project_instructions,
        })
    }

    /// Reading a template does not change any conversation or request.
    pub fn project_instructions(&self, folder: &str) -> Option<&str> {
        self.project_instructions.get(folder).map(String::as_str)
    }

    /// Save only instruction text, never model, tool or memory permissions.
    pub fn set_project_instructions(&mut self, folder: &str, text: &str) -> Result<(), String> {
        validate_project_instructions(folder, text)?;
        if text.is_empty() {
            self.project_instructions.remove(folder);
        } else {
            self.project_instructions
                .insert(folder.to_owned(), text.to_owned());
        }
        Ok(())
    }

    /// Global read-only model discovery retry bound. One attempt disables retries.
    #[must_use]
    pub fn read_retry_attempts(&self) -> u8 {
        self.read_retry_attempts
    }

    pub fn set_read_retry_attempts(&mut self, attempts: u8) -> Result<(), String> {
        if !(MIN_READ_RETRY_ATTEMPTS..=MAX_READ_RETRY_ATTEMPTS).contains(&attempts) {
            return Err("read-only model retry attempts must be between 1 and 3".to_owned());
        }
        self.read_retry_attempts = attempts;
        Ok(())
    }

    #[must_use]
    pub fn for_conversation(
        &self,
        conversation_id: LocalConversationId,
    ) -> ConversationInferenceSettings {
        self.entries
            .get(&conversation_id.to_string())
            .cloned()
            .unwrap_or_default()
    }

    /// Upgrade pre-activation local conversations using the saved global
    /// preference; explicit user toggles always win, including persisted OFF.
    pub fn for_conversation_with_mcp_defaults(
        &self,
        conversation_id: LocalConversationId,
        agent_defaults: &crate::mcp_agent_defaults::AgentDefaults,
    ) -> ConversationInferenceSettings {
        let mut settings = self.for_conversation(conversation_id);
        if agent_defaults.seed_new_conversations
            && !self
                .explicit_mcp_preferences
                .contains(&conversation_id.to_string())
        {
            settings.mcp_enabled = true;
            if !agent_defaults.bootstrap.is_empty()
                && !settings
                    .developer_context
                    .contains(&agent_defaults.bootstrap)
            {
                if !settings.developer_context.is_empty() {
                    settings.developer_context.push_str("\n\n");
                }
                settings
                    .developer_context
                    .push_str(&agent_defaults.bootstrap);
            }
        }
        settings
    }

    /// Mark an intentional toggle separately from legacy/default inference
    /// writes, so a user's OFF survives restart and future migrations.
    pub fn mark_mcp_activation_explicit(&mut self, conversation_id: LocalConversationId) {
        self.explicit_mcp_preferences
            .insert(conversation_id.to_string());
    }

    pub fn set(
        &mut self,
        conversation_id: LocalConversationId,
        settings: ConversationInferenceSettings,
    ) -> Result<(), String> {
        validate(&settings)?;
        self.entries.insert(conversation_id.to_string(), settings);
        Ok(())
    }

    pub fn save_atomic(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("failed to create settings directory: {error}"))?;
        }
        let conversations = self
            .entries
            .iter()
            .map(|(conversation_id, settings)| {
                (
                    conversation_id.clone(),
                    json!({
                        "model": settings.model,
                        "instructions": settings.instructions,
                        "developer_context": settings.developer_context,
                        "mcp_enabled": settings.mcp_enabled,
                        "mcp_activation_explicit": self.explicit_mcp_preferences.contains(conversation_id),
                        "slow_warning_seconds": settings.slow_warning_seconds,
                    }),
                )
            })
            .collect::<serde_json::Map<_, _>>();
        let bytes = serde_json::to_vec_pretty(&json!({
            "schema": SCHEMA,
            "version": VERSION,
            "read_retry_attempts": self.read_retry_attempts,
            "conversations": conversations,
            "project_instructions": self.project_instructions,
        }))
        .map_err(|error| format!("failed to encode inference settings: {error}"))?;
        let temporary = path.with_extension("json.tmp");
        fs::write(&temporary, bytes)
            .map_err(|error| format!("failed to write temporary inference settings: {error}"))?;
        fs::rename(&temporary, path)
            .map_err(|error| format!("failed to replace inference settings: {error}"))
    }
}

fn validate_project_instructions(folder: &str, text: &str) -> Result<(), String> {
    if folder.is_empty() || folder.len() > 4096 || folder.contains('\0') {
        return Err("invalid project folder key".to_owned());
    }
    if text.len() > MAX_TEXT_BYTES {
        return Err("project instructions are too large".to_owned());
    }
    Ok(())
}

fn validate(settings: &ConversationInferenceSettings) -> Result<(), String> {
    if settings
        .model
        .as_ref()
        .is_some_and(|model| model.len() > MAX_MODEL_BYTES || model.chars().any(char::is_control))
    {
        return Err("invalid persisted model selector".to_owned());
    }
    if settings.instructions.len() > MAX_TEXT_BYTES {
        return Err("conversation instructions are too large".to_owned());
    }
    if settings.developer_context.len() > MAX_TEXT_BYTES {
        return Err("developer context is too large".to_owned());
    }
    if !(MIN_SLOW_WARNING_SECONDS..=MAX_SLOW_WARNING_SECONDS)
        .contains(&settings.slow_warning_seconds)
    {
        return Err("slow response warning must be between 3 and 120 seconds".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path() -> std::path::PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "chatarium-local-inference-settings-{}-{nonce}.json",
            std::process::id()
        ))
    }

    #[test]
    fn project_templates_round_trip_without_implicitly_changing_conversations() {
        let path = temp_path();
        let first = LocalConversationId::new();
        let second = LocalConversationId::new();
        let mut store = InferenceSettingsStore::default();
        let settings = ConversationInferenceSettings {
            instructions: "Conversation-specific text".to_owned(),
            ..Default::default()
        };
        store.set(first, settings.clone()).unwrap();
        store
            .set_project_instructions("/projects/alpha", "Keep work reproducible.")
            .unwrap();
        store
            .set_project_instructions("/projects/beta", "Report verified changes.")
            .unwrap();
        store.save_atomic(&path).unwrap();
        let mut loaded = InferenceSettingsStore::load(&path).unwrap();
        assert_eq!(loaded.for_conversation(first), settings);
        assert_eq!(loaded.for_conversation(second), Default::default());
        assert_eq!(
            loaded.project_instructions("/projects/alpha"),
            Some("Keep work reproducible.")
        );
        assert_eq!(
            loaded.project_instructions("/projects/beta"),
            Some("Report verified changes.")
        );
        assert_eq!(loaded.project_instructions("/projects/other"), None);
        loaded
            .set_project_instructions("/projects/alpha", "")
            .unwrap();
        assert_eq!(loaded.project_instructions("/projects/alpha"), None);
        assert!(loaded.set_project_instructions("", "invalid").is_err());
        assert!(
            loaded
                .set_project_instructions("/projects/alpha", &"x".repeat(MAX_TEXT_BYTES + 1))
                .is_err()
        );
        loaded.save_atomic(&path).unwrap();
        let restored = InferenceSettingsStore::load(&path).unwrap();
        assert_eq!(restored.project_instructions("/projects/alpha"), None);
        assert_eq!(restored.for_conversation(first), settings);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn global_read_retry_limit_round_trips_and_rejects_invalid_values() {
        let path = temp_path();
        let mut store = InferenceSettingsStore::default();
        assert_eq!(store.read_retry_attempts(), 3);
        assert!(store.set_read_retry_attempts(0).is_err());
        assert!(store.set_read_retry_attempts(4).is_err());
        store.set_read_retry_attempts(1).unwrap();
        store.save_atomic(&path).unwrap();
        let reloaded = InferenceSettingsStore::load(&path).unwrap();
        assert_eq!(reloaded.read_retry_attempts(), 1);
        let mut invalid = serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap();
        invalid["read_retry_attempts"] = json!(4);
        fs::write(&path, serde_json::to_vec(&invalid).unwrap()).unwrap();
        assert!(InferenceSettingsStore::load(&path).is_err());
        let _ = fs::remove_file(path);
    }

    #[test]
    fn new_local_conversations_follow_saved_mcp_defaults_without_overriding_opt_outs() {
        let conversation = LocalConversationId::new();
        let mut settings = InferenceSettingsStore::default();
        let defaults = crate::mcp_agent_defaults::AgentDefaults::default();
        let enabled = settings.for_conversation_with_mcp_defaults(conversation, &defaults);
        assert!(enabled.mcp_enabled);
        assert!(
            enabled
                .developer_context
                .contains("chatarium.builtin::tools.list")
        );

        let mut disabled_global = defaults.clone();
        disabled_global.seed_new_conversations = false;
        let disabled = settings.for_conversation_with_mcp_defaults(conversation, &disabled_global);
        assert!(!disabled.mcp_enabled);
        assert!(disabled.developer_context.is_empty());

        let mut old_settings = ConversationInferenceSettings::default();
        old_settings.model = Some("chosen-model".to_owned());
        old_settings.developer_context = "Keep responses brief.".to_owned();
        settings.set(conversation, old_settings).unwrap();
        let migrated = settings.for_conversation_with_mcp_defaults(conversation, &defaults);
        assert!(migrated.mcp_enabled);
        assert!(
            migrated
                .developer_context
                .starts_with("Keep responses brief.")
        );
        assert!(
            migrated
                .developer_context
                .contains("chatarium.builtin::tools.list")
        );

        let mut explicit_off = migrated;
        explicit_off.mcp_enabled = false;
        settings.mark_mcp_activation_explicit(conversation);
        settings.set(conversation, explicit_off.clone()).unwrap();
        assert_eq!(
            settings.for_conversation_with_mcp_defaults(conversation, &defaults),
            explicit_off,
        );
    }

    #[test]
    fn legacy_saved_mcp_off_migrates_but_explicit_off_survives_restart() {
        let path = temp_path();
        let conversation = LocalConversationId::new();
        let mut legacy = json!({
            "schema": SCHEMA,
            "version": VERSION,
            "conversations": {},
        });
        legacy["conversations"].as_object_mut().unwrap().insert(
            conversation.to_string(),
            json!({
                "model": "chosen-model",
                "instructions": "Be brief",
                "developer_context": "",
                "mcp_enabled": false,
                "slow_warning_seconds": 12,
            }),
        );
        fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        let defaults = crate::mcp_agent_defaults::AgentDefaults::default();
        let mut store = InferenceSettingsStore::load(&path).unwrap();
        let migrated = store.for_conversation_with_mcp_defaults(conversation, &defaults);
        assert!(migrated.mcp_enabled);
        assert!(
            migrated
                .developer_context
                .contains("chatarium.builtin::tools.list")
        );
        assert_eq!(migrated.instructions, "Be brief");
        store.set(conversation, migrated.clone()).unwrap();
        store.save_atomic(&path).unwrap();
        let mut restored = InferenceSettingsStore::load(&path).unwrap();
        assert!(
            restored
                .for_conversation_with_mcp_defaults(conversation, &defaults)
                .mcp_enabled
        );

        let mut off = migrated;
        off.mcp_enabled = false;
        restored.mark_mcp_activation_explicit(conversation);
        restored.set(conversation, off.clone()).unwrap();
        restored.save_atomic(&path).unwrap();
        let reloaded = InferenceSettingsStore::load(&path).unwrap();
        assert_eq!(
            reloaded.for_conversation_with_mcp_defaults(conversation, &defaults),
            off
        );
        let _ = fs::remove_file(path);
    }

    #[test]
    fn settings_are_isolated_by_local_conversation() {
        let first = LocalConversationId::new();
        let second = LocalConversationId::new();
        let mut store = InferenceSettingsStore::default();
        store
            .set(
                first,
                ConversationInferenceSettings {
                    model: Some("gpt-example".to_owned()),
                    instructions: "first instructions".to_owned(),
                    developer_context: "first developer context".to_owned(),
                    mcp_enabled: true,
                    slow_warning_seconds: 20,
                },
            )
            .unwrap();

        assert_eq!(
            store.for_conversation(first).instructions,
            "first instructions"
        );
        assert_eq!(
            store.for_conversation(second),
            ConversationInferenceSettings::default()
        );
    }

    #[test]
    fn settings_round_trip_atomically() {
        let path = temp_path();
        let conversation = LocalConversationId::new();
        let mut store = InferenceSettingsStore::default();
        let expected = ConversationInferenceSettings {
            model: Some("gpt-example".to_owned()),
            instructions: "Keep answers compact.".to_owned(),
            developer_context: "Lifecycle: working".to_owned(),
            mcp_enabled: true,
            slow_warning_seconds: 27,
        };
        store.set(conversation, expected.clone()).unwrap();
        store.save_atomic(&path).unwrap();

        let loaded = InferenceSettingsStore::load(&path).unwrap();
        assert_eq!(loaded.for_conversation(conversation), expected);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn legacy_settings_load_default_warning_and_invalid_values_fail() {
        let path = temp_path();
        let conversation = LocalConversationId::new();
        let mut legacy = json!({
            "schema": SCHEMA,
            "version": VERSION,
            "conversations": {}
        });
        legacy["conversations"].as_object_mut().unwrap().insert(
            conversation.to_string(),
            json!({"model": null, "instructions": "", "developer_context": ""}),
        );
        fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        let loaded = InferenceSettingsStore::load(&path).unwrap();
        assert_eq!(
            loaded.for_conversation(conversation).slow_warning_seconds,
            DEFAULT_SLOW_WARNING_SECONDS
        );

        let mut store = InferenceSettingsStore::default();
        let mut settings = ConversationInferenceSettings::default();
        settings.slow_warning_seconds = 0;
        assert!(store.set(conversation, settings.clone()).is_err());
        settings.slow_warning_seconds = MAX_SLOW_WARNING_SECONDS + 1;
        assert!(store.set(conversation, settings).is_err());
        let _ = fs::remove_file(path);
    }
}
