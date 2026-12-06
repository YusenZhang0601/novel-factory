use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LlmProtocol {
    OpenaiChat,
    OpenaiResponses,
    AnthropicMessages,
    Gemini,
}

impl Default for LlmProtocol {
    fn default() -> Self {
        Self::OpenaiChat
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, ToSchema)]
pub struct ModelPricing {
    #[serde(default)]
    pub input: f64,
    #[serde(default)]
    pub cached_input: f64,
    #[serde(default)]
    pub output: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProviderConfig {
    #[serde(default)]
    pub protocol: LlmProtocol,
    pub base_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models_url: Option<String>,
    /// Environment variable name holding the API key (NEVER a literal key!)
    #[serde(default)]
    pub api_key_env: String,
    /// Optional explicit honest User-Agent (defaults to "novel-factory/0.1")
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    /// Optional provider-scoped session header (e.g. "x-opencode-session" ONLY for OpenCode Go)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_header: Option<String>,
    /// Optional reasoning field name on OpenAI-compatible deltas/messages (e.g. "reasoning_content")
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_field: Option<String>,
    /// Provider-scoped extra headers (never leaked to other providers)
    #[serde(default)]
    pub headers: HashMap<String, String>,
    /// If true, never send `temperature` to this provider (e.g. reasoning/next-gen models that reject it)
    #[serde(default)]
    pub omit_temperature: bool,
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: u64,
    #[serde(default = "default_max_retries")]
    pub max_retries: u32,
    /// Per-model pricing overrides ($ per 1M tokens)
    #[serde(default)]
    pub pricing_per_1m: HashMap<String, ModelPricing>,
    #[serde(default)]
    pub input_cost_per_1m: f64,
    #[serde(default)]
    pub cached_input_cost_per_1m: f64,
    #[serde(default)]
    pub output_cost_per_1m: f64,
}

impl ProviderConfig {
    /// Resolves `(input, cached_input, output)` $/1M rates for `model`, checking `pricing_per_1m` first.
    pub fn pricing_for(&self, model: &str) -> (f64, f64, f64) {
        if let Some(p) = self.pricing_per_1m.get(model) {
            (p.input, p.cached_input, p.output)
        } else {
            (
                self.input_cost_per_1m,
                self.cached_input_cost_per_1m,
                self.output_cost_per_1m,
            )
        }
    }
}

fn default_timeout_secs() -> u64 {
    180
}
fn default_max_retries() -> u32 {
    3
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RoleRoute {
    pub provider: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    /// If true, omit `temperature` parameter even if workflow specifies a default temperature_override
    #[serde(default)]
    pub omit_temperature: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    #[serde(
        default,
        alias = "max_tokens_per_chapter",
        skip_serializing_if = "Option::is_none"
    )]
    pub max_chapter_tokens_budget: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, ToSchema)]
pub struct ModelsConfig {
    #[serde(default)]
    pub providers: HashMap<String, ProviderConfig>,
    #[serde(default)]
    pub roles: HashMap<String, RoleRoute>,
}

impl ModelsConfig {
    pub fn default_config() -> Self {
        let mut providers = HashMap::new();
        providers.insert(
            "opencode_go_openai".to_string(),
            ProviderConfig {
                protocol: LlmProtocol::OpenaiChat,
                base_url: "https://opencode.ai/inference/go/openai/v1".to_string(),
                models_url: Some("https://opencode.ai/inference/go/v1/models".to_string()),
                api_key_env: "OPENCODE_GO_API_KEY".to_string(),
                user_agent: Some("novel-factory/0.1".to_string()),
                session_header: Some("x-opencode-session".to_string()),
                reasoning_field: Some("reasoning_content".to_string()),
                headers: HashMap::new(),
                omit_temperature: false,
                timeout_secs: 180,
                max_retries: 3,
                pricing_per_1m: HashMap::new(),
                input_cost_per_1m: 0.25,
                cached_input_cost_per_1m: 0.025,
                output_cost_per_1m: 0.75,
            },
        );
        providers.insert(
            "opencode_go_anthropic".to_string(),
            ProviderConfig {
                protocol: LlmProtocol::AnthropicMessages,
                base_url: "https://opencode.ai/inference/go/anthropic/v1".to_string(),
                models_url: Some("https://opencode.ai/inference/go/v1/models".to_string()),
                api_key_env: "OPENCODE_GO_API_KEY".to_string(),
                user_agent: Some("novel-factory/0.1".to_string()),
                session_header: Some("x-opencode-session".to_string()),
                reasoning_field: None,
                headers: HashMap::new(),
                omit_temperature: false,
                timeout_secs: 180,
                max_retries: 3,
                pricing_per_1m: HashMap::new(),
                input_cost_per_1m: 0.8,
                cached_input_cost_per_1m: 0.08,
                output_cost_per_1m: 4.0,
            },
        );
        providers.insert(
            "deepseek".to_string(),
            ProviderConfig {
                protocol: LlmProtocol::OpenaiChat,
                base_url: "https://api.deepseek.com/v1".to_string(),
                models_url: None,
                api_key_env: "DEEPSEEK_API_KEY".to_string(),
                user_agent: Some("novel-factory/0.1".to_string()),
                session_header: None,
                reasoning_field: Some("reasoning_content".to_string()),
                headers: HashMap::new(),
                omit_temperature: false,
                timeout_secs: 180,
                max_retries: 3,
                pricing_per_1m: HashMap::new(),
                input_cost_per_1m: 0.27,
                cached_input_cost_per_1m: 0.07,
                output_cost_per_1m: 1.10,
            },
        );

        let mut roles = HashMap::new();
        for (role, prov, model, temp) in [
            ("planner", "opencode_go_openai", "deepseek-v4.1-flash", 0.5),
            ("writer", "opencode_go_openai", "deepseek-v4.1-flash", 0.8),
            ("critic", "opencode_go_anthropic", "qwen4-max", 0.3),
            ("de_ai", "opencode_go_anthropic", "qwen4-max", 0.4),
            ("extractor", "opencode_go_openai", "deepseek-v4.1-flash", 0.1),
            ("deconstructor", "opencode_go_openai", "deepseek-v4.1-flash", 0.3),
            ("world_tick", "opencode_go_openai", "deepseek-v4.1-flash", 0.4),
        ] {
            roles.insert(
                role.to_string(),
                RoleRoute {
                    provider: prov.to_string(),
                    model: model.to_string(),
                    temperature: Some(temp),
                    omit_temperature: false,
                    max_tokens: Some(8192),
                    max_chapter_tokens_budget: Some(150_000),
                },
            );
        }

        Self { providers, roles }
    }
}
