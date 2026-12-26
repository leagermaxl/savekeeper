//! LLM classifier abstraction, providers, prompt, privacy and cache (SPEC-08).
//!
//! The crate classifies folders that rules and heuristics left as
//! [`Category::Unknown`](sk_core::model::Category::Unknown). It is optional
//! (principle P4): with `llm.mode = off` it makes no network requests.

mod anthropic;
mod apply;
mod cache;
mod classifier;
mod detect;
mod error;
mod example;
mod health;
mod http;
#[cfg(any(test, feature = "mock"))]
pub mod mock;
mod ollama;
mod openai_compat;
mod peek;
pub mod privacy;
mod prompt;
mod recommended;
mod request;
mod runner;
mod secret;
mod types;
mod usage;
pub mod validate;

pub use anthropic::{
    AnthropicClassifier, ANTHROPIC_ENDPOINT, ANTHROPIC_MAX_TOKENS, ANTHROPIC_PROVIDER,
    ANTHROPIC_VERSION,
};
pub use apply::{apply_classification, LLM_EVIDENCE_KEY};
pub use cache::{
    cache_key, LlmCache, CACHE_FILE, CACHE_TTL_DAYS, COMPACT_MAX_LINES, COMPACT_STALE_RATIO,
};
pub use classifier::Classifier;
pub use detect::{
    detect_local_providers, detect_local_providers_at, endpoint_is_local, probe_server,
    DetectedProvider, DETECT_TIMEOUT, LOCAL_CANDIDATES,
};
pub use error::LlmError;
pub use example::example_items;
pub use health::{classifier_health, llm_health, LlmHealth, LlmHealthStatus};
pub use ollama::{OllamaClassifier, HEALTH_TIMEOUT, OLLAMA_PROVIDER};
pub use openai_compat::{
    OpenAiCompatClassifier, FALLBACK_SCHEMA_INTRO, JSON_SCHEMA_NAME, OPENAI_COMPAT_PROVIDER,
};
pub use peek::{
    content_peek, is_secret_key, scrub_secrets, CREDENTIAL_EXTENSIONS, LONG_RUN_MIN_LEN,
    PEEK_EXTENSIONS, PEEK_HEAD_BYTES, PEEK_MAX_FILES, PEEK_MAX_FILE_BYTES,
};
pub use privacy::{final_check, PrivacyViolation};
pub use prompt::{PROMPT_VERSION, RESPONSE_SCHEMA, SYSTEM_PROMPT};
pub use recommended::{
    ollama_pull_command, recommendations, recommended_models, Recommendation, RecommendedModel,
    RecommendedProvider, RECOMMENDED_TEXT_PREFIX, RECOMMENDED_YAML,
};
pub use request::{
    item_for_prompt, summary_for_prompt, user_message, RequestPreview, MAX_NAME_CHARS,
    MAX_SUMMARY_CHARS, PREVIEW_SAMPLE_ITEMS,
};
pub use runner::{
    first_items, no_api_key_issue, selection_priority, ClassifyRunner, RunOutput, BACKOFF_BASE,
    ISSUE_SOURCE, MAX_BATCH_INPUT_CHARS, MAX_PRIORITY_BYTES, MAX_PROVIDER_FAILURES, MAX_RETRIES,
    MAX_RETRY_AFTER, MIN_PHASE_BUDGET, RECENCY_HALF_LIFE_DAYS,
};
pub use secret::{
    api_key_state, ApiKeyState, CredentialManagerStore, EnvStore, FallbackStore, SecretError,
    SecretStore, API_KEY_NAME, CREDENTIAL_SERVICE, CREDENTIAL_TARGET_PREFIX,
};
pub use types::{Classification, ClassifierInfo, ClassifyItem, ContentPeek, HealthReport};
pub use usage::{
    CostEstimate, ModelPricing, UsageStats, EST_INPUT_TOKENS_PER_ITEM, EST_OUTPUT_TOKENS_PER_ITEM,
};
pub use validate::{parse_response, ParsedResponse};

/// Secret values of [`SecretStore`] (SPEC-08 §4.10), re-exported from `secrecy`.
pub use secrecy::{ExposeSecret, SecretString};
/// The `llm` config section (SPEC-08 §4.4); defined in `sk-core::config`.
pub use sk_core::config::{
    ApiKeySource, CloudLlmConfig, CloudLlmKind, LlmConfig, LocalLlmConfig, LocalLlmKind,
};
/// `llm.mode` (SPEC-02 §6); defined in `sk-core::model`.
pub use sk_core::model::LlmMode;
