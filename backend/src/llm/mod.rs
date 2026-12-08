pub mod parser;

use crate::config::models_yaml::{LlmProtocol, ProviderConfig, RoleRoute};
use crate::config::ConfigStore;
use crate::error::{AppError, AppResult};
use crate::models::review::UsageMetrics;
use futures_util::StreamExt;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, AUTHORIZATION, CONTENT_TYPE, USER_AGENT};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

pub const DEFAULT_USER_AGENT: &str = "novel-factory/0.1";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone)]
pub struct LlmRequest {
    pub role: String,
    /// Immutable prefix (system prompt + static world canon) kept strictly stable for KV Prefix Caching
    pub immutable_system_prefix: String,
    /// Dynamic user prompt (trailing context + scene blueprint + task anchor)
    pub dynamic_user_prompt: String,
    /// Stable opaque logical session ID (e.g., "nf-{book_id}-ch{n}"), ONLY sent on providers with `session_header`!
    pub logical_session_id: String,
    pub temperature_override: Option<f32>,
    pub reasoning_effort_override: Option<String>,
    pub max_tokens_override: Option<u32>,
    /// Tokens already spent on this chapter so far (for circuit breaker)
    pub chapter_tokens_so_far: u64,
    pub book_max_tokens_per_chapter: u64,
}

#[derive(Debug, Clone)]
pub struct LlmResponse {
    pub content: String,
    pub reasoning_content: String,
    pub usage: UsageMetrics,
}

#[derive(Debug, Clone)]
pub enum StreamDelta {
    Token(String),
    Reasoning(String),
    Done(LlmResponse),
    Error(String),
}

/// Builds exact HTTP headers for a provider call.
/// SECURITY & PROTOCOL GUARANTEES:
/// 1. `session_header` (e.g. `x-opencode-session`) is ONLY emitted if THIS provider explicitly declares it.
/// 2. Provider `headers` are strictly scoped to THIS provider.
/// 3. `User-Agent` is always an honest Novel Factory UA (`novel-factory/0.1` default) — NEVER `reqwest/...` and NEVER spoofs `opencode/...`.
pub fn build_provider_headers(
    provider: &ProviderConfig,
    api_key: &str,
    logical_session_id: &str,
) -> AppResult<HashMap<String, String>> {
    let mut out = HashMap::new();
    out.insert("content-type".to_string(), "application/json".to_string());

    // Honest own User-Agent (reject accidental opencode CLI spoofing)
    let ua = provider
        .user_agent
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.to_ascii_lowercase().starts_with("opencode/"))
        .unwrap_or(DEFAULT_USER_AGENT);
    out.insert("user-agent".to_string(), ua.to_string());

    // Protocol-specific authentication headers
    match provider.protocol {
        LlmProtocol::OpenaiChat | LlmProtocol::OpenaiResponses => {
            if !api_key.is_empty() {
                out.insert("authorization".to_string(), format!("Bearer {}", api_key));
            }
        }
        LlmProtocol::AnthropicMessages => {
            if !api_key.is_empty() {
                out.insert("x-api-key".to_string(), api_key.to_string());
            }
            out.insert("anthropic-version".to_string(), "2023-06-01".to_string());
        }
        LlmProtocol::Gemini => {
            if !api_key.is_empty() {
                out.insert("x-goog-api-key".to_string(), api_key.to_string());
            }
        }
    }

    // Provider-scoped custom headers
    for (k, v) in &provider.headers {
        let lower = k.trim().to_ascii_lowercase();
        if !lower.is_empty() {
            out.insert(lower, v.clone());
        }
    }

    // Re-enforce anti-spoofing User-Agent guard AFTER merging custom headers so headers cannot spoof opencode/*
    let final_ua = out
        .get("user-agent")
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| {
            !s.is_empty()
                && !s.to_ascii_lowercase().starts_with("opencode/")
                && !s.to_ascii_lowercase().starts_with("reqwest/")
        })
        .unwrap_or(DEFAULT_USER_AGENT)
        .to_string();
    out.insert("user-agent".to_string(), final_ua);

    // Provider-scoped session header (e.g. x-opencode-session ONLY for OpenCode Go profile!)
    if let Some(ref sh) = provider.session_header {
        let header_name = sh.trim().to_ascii_lowercase();
        if !header_name.is_empty() && !logical_session_id.trim().is_empty() {
            out.insert(header_name, logical_session_id.to_string());
        }
    }

    Ok(out)
}

fn to_reqwest_headers(map: &HashMap<String, String>) -> AppResult<HeaderMap> {
    let mut headers = HeaderMap::new();
    for (k, v) in map {
        let name = HeaderName::from_bytes(k.as_bytes())
            .map_err(|e| AppError::BadRequest(format!("Invalid header name '{k}': {e}")))?;
        let val = HeaderValue::from_str(v)
            .map_err(|e| AppError::BadRequest(format!("Invalid header value for '{k}': {e}")))?;
        match name {
            CONTENT_TYPE | USER_AGENT | AUTHORIZATION => {
                headers.insert(name, val);
            }
            _ => {
                headers.insert(name, val);
            }
        }
    }
    Ok(headers)
}

#[derive(Clone)]
pub struct LlmRouter {
    config: ConfigStore,
    client: reqwest::Client,
}

impl LlmRouter {
    pub fn new(config: ConfigStore) -> Self {
        let client = reqwest::Client::builder()
            .user_agent(DEFAULT_USER_AGENT)
            .build()
            .expect("Failed to initialize reqwest rustls client");
        Self { config, client }
    }

    pub fn resolve_route(&self, role: &str) -> AppResult<(String, RoleRoute, ProviderConfig)> {
        let snap = self.config.snapshot();
        let route = snap
            .models
            .roles
            .get(role)
            .or_else(|| snap.models.roles.get("writer"))
            .or_else(|| snap.models.roles.values().next())
            .cloned()
            .ok_or_else(|| {
                AppError::LlmError(format!(
                    "No model role configured for '{role}' in /data/config/models.yaml"
                ))
            })?;

        let provider = snap
            .models
            .providers
            .get(&route.provider)
            .cloned()
            .ok_or_else(|| {
                AppError::LlmError(format!(
                    "Provider '{}' referenced by role '{role}' not found in models.yaml",
                    route.provider
                ))
            })?;

        Ok((route.provider.clone(), route, provider))
    }

    fn resolve_api_key(&self, provider_id: &str, provider: &ProviderConfig) -> AppResult<String> {
        if provider.api_key_env.trim().is_empty() {
            return Ok(String::new());
        }
        let env_name = provider.api_key_env.trim();
        std::env::var(env_name).map_err(|_| {
            AppError::LlmError(format!(
                "Provider '{}' requires environment variable '{}' to be set",
                provider_id, env_name
            ))
        })
    }

    fn check_circuit_breaker(&self, req: &LlmRequest, route: &RoleRoute) -> AppResult<()> {
        let role_cap = route.max_chapter_tokens_budget.unwrap_or(u64::MAX);
        let book_cap = if req.book_max_tokens_per_chapter > 0 {
            req.book_max_tokens_per_chapter
        } else {
            u64::MAX
        };
        let cap = role_cap.min(book_cap);
        if req.chapter_tokens_so_far >= cap {
            return Err(AppError::Unprocessable {
                code: "TOKEN_CIRCUIT_BREAKER".to_string(),
                message: format!(
                    "Chapter token circuit breaker tripped ({} >= {} tokens)",
                    req.chapter_tokens_so_far, cap
                ),
                details: Some(serde_json::json!({
                    "tokens_used": req.chapter_tokens_so_far,
                    "budget_cap": cap
                })),
            });
        }
        Ok(())
    }

    /// Executes a non-streaming LLM completion with jittered exponential backoff retries.
    pub async fn complete(&self, req: LlmRequest) -> AppResult<LlmResponse> {
        let (provider_id, route, provider) = self.resolve_route(&req.role)?;
        self.check_circuit_breaker(&req, &route)?;
        let api_key = self.resolve_api_key(&provider_id, &provider)?;

        let mut last_err = String::new();
        let retries = provider.max_retries.max(1);

        for attempt in 0..retries {
            match self
                .complete_once(&provider_id, &route, &provider, &api_key, &req)
                .await
            {
                Ok(resp) => return Ok(resp),
                Err((retryable, msg)) => {
                    last_err = msg;
                    if !retryable || attempt + 1 >= retries {
                        break;
                    }
                    let base_ms = 600u64 * (1u64 << attempt.min(4));
                    let jitter = (chrono::Utc::now().timestamp_subsec_millis() % 300) as u64;
                    tokio::time::sleep(Duration::from_millis(base_ms + jitter)).await;
                }
            }
        }

        Err(AppError::LlmError(last_err))
    }

    async fn complete_once(
        &self,
        provider_id: &str,
        route: &RoleRoute,
        provider: &ProviderConfig,
        api_key: &str,
        req: &LlmRequest,
    ) -> Result<LlmResponse, (bool, String)> {
        let started = Instant::now();
        let hdr_map = build_provider_headers(provider, api_key, &req.logical_session_id)
            .map_err(|e| (false, e.to_string()))?;
        let headers = to_reqwest_headers(&hdr_map).map_err(|e| (false, e.to_string()))?;
        let mut temperature = resolve_temperature(provider, route, req.temperature_override);
        let mut reasoning_effort =
            resolve_reasoning_effort(route, req.reasoning_effort_override.as_deref());
        let max_tokens = req.max_tokens_override.or(route.max_tokens).unwrap_or(8192);

        let mut url = String::new();
        let mut status = reqwest::StatusCode::OK;
        let mut text = String::new();

        // Allow up to 2 automatic parameter-stripping retries (temperature + reasoning_effort)
        for _param_attempt in 0..3 {
            let (req_url, body) = build_request_payload(
                provider,
                &route.model,
                &req.immutable_system_prefix,
                &req.dynamic_user_prompt,
                temperature,
                reasoning_effort.as_deref(),
                max_tokens,
                false,
            );
            url = req_url;

            let resp = self
                .client
                .post(&url)
                .headers(headers.clone())
                .timeout(Duration::from_secs(provider.timeout_secs.max(15)))
                .json(&body)
                .send()
                .await
                .map_err(|e| (true, format!("HTTP transport error to {provider_id}: {e}")))?;

            status = resp.status();
            text = resp
                .text()
                .await
                .map_err(|e| (true, format!("Read response body error: {e}")))?;

            let mut stripped = false;
            if temperature.is_some() && is_temperature_unsupported_400(status.as_u16(), &text) {
                temperature = None;
                stripped = true;
            }
            if reasoning_effort.is_some()
                && is_reasoning_effort_unsupported_400(status.as_u16(), &text)
            {
                reasoning_effort = None;
                stripped = true;
            }
            if !stripped {
                break;
            }
        }
        let _ = url;

        if !status.is_success() {
            let retryable = matches!(status.as_u16(), 429 | 500 | 502 | 503 | 504 | 529);
            return Err((
                retryable,
                format!(
                    "Provider '{provider_id}' HTTP {}: {}",
                    status.as_u16(),
                    text.chars().take(400).collect::<String>()
                ),
            ));
        }

        let json: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| (false, format!("Invalid JSON from {provider_id}: {e}")))?;

        let latency_ms = started.elapsed().as_millis() as u64;
        parse_non_stream_response(provider_id, &route.model, &req.role, provider, &json, latency_ms)
            .map_err(|e| (false, e))
    }

    /// Streams LLM tokens via channel (used by SSE endpoints for live drafting/deconstruction).
    pub async fn stream_complete(&self, req: LlmRequest) -> AppResult<mpsc::Receiver<StreamDelta>> {
        let (provider_id, route, provider) = self.resolve_route(&req.role)?;
        self.check_circuit_breaker(&req, &route)?;
        let api_key = self.resolve_api_key(&provider_id, &provider)?;

        let hdr_map = build_provider_headers(&provider, &api_key, &req.logical_session_id)?;
        let headers = to_reqwest_headers(&hdr_map)?;
        let mut temperature = resolve_temperature(&provider, &route, req.temperature_override);
        let mut reasoning_effort =
            resolve_reasoning_effort(&route, req.reasoning_effort_override.as_deref());
        let max_tokens = req.max_tokens_override.or(route.max_tokens).unwrap_or(8192);

        let client = self.client.clone();
        let (tx, rx) = mpsc::channel::<StreamDelta>(64);

        tokio::spawn(async move {
            let started = Instant::now();
            let mut resp_opt = None;

            for _param_attempt in 0..3 {
                let (url, body) = build_request_payload(
                    &provider,
                    &route.model,
                    &req.immutable_system_prefix,
                    &req.dynamic_user_prompt,
                    temperature,
                    reasoning_effort.as_deref(),
                    max_tokens,
                    true,
                );
                let resp_res = client
                    .post(&url)
                    .headers(headers.clone())
                    .timeout(Duration::from_secs(provider.timeout_secs.max(30)))
                    .json(&body)
                    .send()
                    .await;

                let r = match resp_res {
                    Ok(r) => r,
                    Err(e) => {
                        let _ = tx
                            .send(StreamDelta::Error(format!(
                                "HTTP stream error to {provider_id}: {e}"
                            )))
                            .await;
                        return;
                    }
                };

                if r.status().is_success() {
                    resp_opt = Some(r);
                    break;
                }

                let code = r.status().as_u16();
                let err_txt = r.text().await.unwrap_or_default();
                let mut stripped = false;
                if temperature.is_some() && is_temperature_unsupported_400(code, &err_txt) {
                    temperature = None;
                    stripped = true;
                }
                if reasoning_effort.is_some()
                    && is_reasoning_effort_unsupported_400(code, &err_txt)
                {
                    reasoning_effort = None;
                    stripped = true;
                }
                if !stripped {
                    let _ = tx
                        .send(StreamDelta::Error(format!(
                            "Provider '{provider_id}' HTTP {code}: {}",
                            err_txt.chars().take(400).collect::<String>()
                        )))
                        .await;
                    return;
                }
            }

            let resp = match resp_opt {
                Some(r) => r,
                None => {
                    let _ = tx
                        .send(StreamDelta::Error(format!(
                            "Provider '{provider_id}' failed after parameter fallback retries"
                        )))
                        .await;
                    return;
                }
            };

            let mut full_content = String::new();
            let mut full_reasoning = String::new();
            let mut in_tok = 0u64;
            let mut cached_tok = 0u64;
            let mut out_tok = 0u64;
            // Buffer raw bytes and decode only complete '\n'-delimited lines so multi-byte CJK UTF-8
            // characters split across TCP chunks never corrupt into U+FFFD!
            let mut raw_buf: Vec<u8> = Vec::new();
            let reasoning_key = provider
                .reasoning_field
                .as_deref()
                .unwrap_or("reasoning_content");

            let mut byte_stream = resp.bytes_stream();
            while let Some(chunk_res) = byte_stream.next().await {
                match chunk_res {
                    Ok(bytes) => {
                        raw_buf.extend_from_slice(&bytes);
                        while let Some(pos) = raw_buf.iter().position(|&b| b == b'\n') {
                            let line_bytes: Vec<u8> = raw_buf.drain(..=pos).collect();
                            let line_str = String::from_utf8_lossy(&line_bytes);
                            let line = line_str.trim();

                            if line.is_empty() || line.starts_with(':') || line.starts_with("event:") {
                                continue;
                            }
                            let data_str = line.strip_prefix("data:").map(str::trim).unwrap_or(line);
                            if data_str == "[DONE]" {
                                continue;
                            }
                            if let Ok(ev_json) = serde_json::from_str::<serde_json::Value>(data_str) {
                                let (tok_opt, reason_opt, u_opt) =
                                    extract_stream_chunk(&provider.protocol, &ev_json, reasoning_key);
                                if let Some(r) = reason_opt {
                                    if !r.is_empty() {
                                        full_reasoning.push_str(&r);
                                        let _ = tx.send(StreamDelta::Reasoning(r)).await;
                                    }
                                }
                                if let Some(t) = tok_opt {
                                    if !t.is_empty() {
                                        full_content.push_str(&t);
                                        let _ = tx.send(StreamDelta::Token(t)).await;
                                    }
                                }
                                if let Some((i, c, o)) = u_opt {
                                    if i > 0 {
                                        in_tok = i;
                                    }
                                    if c > 0 {
                                        cached_tok = c;
                                    }
                                    if o > 0 {
                                        out_tok = o;
                                    }
                                }
                            }
                        }
                    }
                    Err(e) => {
                        let _ = tx
                            .send(StreamDelta::Error(format!("Stream read error: {e}")))
                            .await;
                        return;
                    }
                }
            }

            let latency_ms = started.elapsed().as_millis() as u64;
            let (in_rate, cached_rate, out_rate) = provider.pricing_for(&route.model);
            let cost_usd = compute_cost(in_rate, cached_rate, out_rate, in_tok, cached_tok, out_tok);
            let _ = tx
                .send(StreamDelta::Done(LlmResponse {
                    content: full_content,
                    reasoning_content: full_reasoning,
                    usage: UsageMetrics {
                        provider: provider_id,
                        model: route.model,
                        role: req.role,
                        input_tokens: in_tok,
                        cached_tokens: cached_tok,
                        output_tokens: out_tok,
                        latency_ms,
                        cost_usd,
                    },
                }))
                .await;
        });

        Ok(rx)
    }
}

/// Resolves effective temperature honoring `omit_temperature` on either provider or role.
pub fn resolve_temperature(
    provider: &ProviderConfig,
    route: &RoleRoute,
    override_temp: Option<f32>,
) -> Option<f32> {
    if provider.omit_temperature || route.omit_temperature {
        None
    } else {
        override_temp.or(route.temperature)
    }
}

/// Detects upstream HTTP 400 responses rejecting the `temperature` parameter
/// (e.g. Anthropic `temperature is deprecated` or OpenAI Responses `Unsupported parameter: 'temperature'`).
pub fn is_temperature_unsupported_400(status_code: u16, body: &str) -> bool {
    if status_code != 400 {
        return false;
    }
    let lower = body.to_ascii_lowercase();
    lower.contains("temperature")
        && (lower.contains("unsupported")
            || lower.contains("deprecated")
            || lower.contains("not supported")
            || lower.contains("invalid_request_error")
            || lower.contains("unknown parameter"))
}

/// Resolves effective reasoning effort (`override_effort` takes precedence over `route.reasoning_effort`).
pub fn resolve_reasoning_effort(
    route: &RoleRoute,
    override_effort: Option<&str>,
) -> Option<String> {
    override_effort
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| {
            route
                .reasoning_effort
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
        })
}

/// Detects upstream HTTP 400 responses rejecting `reasoning_effort` / `reasoning` parameter.
pub fn is_reasoning_effort_unsupported_400(status_code: u16, body: &str) -> bool {
    if status_code != 400 {
        return false;
    }
    let lower = body.to_ascii_lowercase();
    (lower.contains("reasoning_effort")
        || lower.contains("reasoning.effort")
        || (lower.contains("reasoning") && lower.contains("effort")))
        && (lower.contains("unsupported")
            || lower.contains("deprecated")
            || lower.contains("not supported")
            || lower.contains("invalid")
            || lower.contains("unknown")
            || lower.contains("unrecognized")
            || lower.contains("extra_forbidden"))
}

pub fn build_request_payload(
    provider: &ProviderConfig,
    model: &str,
    immutable_system_prefix: &str,
    dynamic_user_prompt: &str,
    temperature: Option<f32>,
    reasoning_effort: Option<&str>,
    max_tokens: u32,
    stream: bool,
) -> (String, serde_json::Value) {
    let base = provider.base_url.trim_end_matches('/');
    match provider.protocol {
        LlmProtocol::OpenaiChat => {
            let url = format!("{base}/chat/completions");
            let mut body = serde_json::json!({
                "model": model,
                "messages": [
                    { "role": "system", "content": immutable_system_prefix },
                    { "role": "user", "content": dynamic_user_prompt }
                ],
                "max_tokens": max_tokens,
                "stream": stream
            });
            if let Some(t) = temperature {
                body["temperature"] = serde_json::json!(t);
            }
            if let Some(eff) = reasoning_effort.map(str::trim).filter(|s| !s.is_empty()) {
                body["reasoning_effort"] = serde_json::json!(eff);
            }
            if stream {
                body["stream_options"] = serde_json::json!({ "include_usage": true });
            }
            (url, body)
        }
        LlmProtocol::OpenaiResponses => {
            let url = format!("{base}/responses");
            let mut body = serde_json::json!({
                "model": model,
                "instructions": immutable_system_prefix,
                "input": dynamic_user_prompt,
                "max_output_tokens": max_tokens,
                "stream": stream
            });
            if let Some(t) = temperature {
                body["temperature"] = serde_json::json!(t);
            }
            if let Some(eff) = reasoning_effort
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("none"))
            {
                body["reasoning"] = serde_json::json!({ "effort": eff });
            }
            (url, body)
        }
        LlmProtocol::AnthropicMessages => {
            let url = format!("{base}/messages");
            let mut body = serde_json::json!({
                "model": model,
                "system": [
                    {
                        "type": "text",
                        "text": immutable_system_prefix,
                        "cache_control": { "type": "ephemeral" }
                    }
                ],
                "messages": [
                    { "role": "user", "content": dynamic_user_prompt }
                ],
                "max_tokens": max_tokens,
                "stream": stream
            });
            if let Some(t) = temperature {
                body["temperature"] = serde_json::json!(t);
            }
            (url, body)
        }
        LlmProtocol::Gemini => {
            let action = if stream {
                "streamGenerateContent?alt=sse"
            } else {
                "generateContent"
            };
            let url = format!("{base}/models/{model}:{action}");
            let mut gen_cfg = serde_json::json!({
                "maxOutputTokens": max_tokens
            });
            if let Some(t) = temperature {
                gen_cfg["temperature"] = serde_json::json!(t);
            }
            let body = serde_json::json!({
                "systemInstruction": {
                    "parts": [{ "text": immutable_system_prefix }]
                },
                "contents": [
                    {
                        "role": "user",
                        "parts": [{ "text": dynamic_user_prompt }]
                    }
                ],
                "generationConfig": gen_cfg
            });
            (url, body)
        }
    }
}

fn parse_non_stream_response(
    provider_id: &str,
    model: &str,
    role: &str,
    provider: &ProviderConfig,
    json: &serde_json::Value,
    latency_ms: u64,
) -> Result<LlmResponse, String> {
    let (in_rate, cached_rate, out_rate) = provider.pricing_for(model);
    let reasoning_key = provider
        .reasoning_field
        .as_deref()
        .unwrap_or("reasoning_content");
    match provider.protocol {
        LlmProtocol::OpenaiChat => {
            let msg = &json["choices"][0]["message"];
            let content = msg["content"].as_str().unwrap_or("").to_string();
            let reasoning = msg[reasoning_key].as_str().unwrap_or("").to_string();
            let usage = &json["usage"];
            let in_tok = usage["prompt_tokens"].as_u64().unwrap_or(0);
            let cached_tok = usage["prompt_tokens_details"]["cached_tokens"]
                .as_u64()
                .or_else(|| usage["prompt_cache_hit_tokens"].as_u64())
                .unwrap_or(0);
            let out_tok = usage["completion_tokens"].as_u64().unwrap_or(0);
            let cost = compute_cost(in_rate, cached_rate, out_rate, in_tok, cached_tok, out_tok);
            Ok(LlmResponse {
                content,
                reasoning_content: reasoning,
                usage: UsageMetrics {
                    provider: provider_id.to_string(),
                    model: model.to_string(),
                    role: role.to_string(),
                    input_tokens: in_tok,
                    cached_tokens: cached_tok,
                    output_tokens: out_tok,
                    latency_ms,
                    cost_usd: cost,
                },
            })
        }
        LlmProtocol::OpenaiResponses => {
            let mut content = json["output_text"].as_str().unwrap_or("").to_string();
            if content.is_empty() {
                if let Some(arr) = json["output"].as_array() {
                    for item in arr {
                        if let Some(parts) = item["content"].as_array() {
                            for p in parts {
                                if let Some(t) = p["text"].as_str() {
                                    content.push_str(t);
                                }
                            }
                        }
                    }
                }
            }
            let usage = &json["usage"];
            let in_tok = usage["input_tokens"].as_u64().unwrap_or(0);
            let cached_tok = usage["input_tokens_details"]["cached_tokens"]
                .as_u64()
                .unwrap_or(0);
            let out_tok = usage["output_tokens"].as_u64().unwrap_or(0);
            let cost = compute_cost(in_rate, cached_rate, out_rate, in_tok, cached_tok, out_tok);
            Ok(LlmResponse {
                content,
                reasoning_content: String::new(),
                usage: UsageMetrics {
                    provider: provider_id.to_string(),
                    model: model.to_string(),
                    role: role.to_string(),
                    input_tokens: in_tok,
                    cached_tokens: cached_tok,
                    output_tokens: out_tok,
                    latency_ms,
                    cost_usd: cost,
                },
            })
        }
        LlmProtocol::AnthropicMessages => {
            let mut content = String::new();
            let mut reasoning = String::new();
            if let Some(arr) = json["content"].as_array() {
                for block in arr {
                    let btype = block["type"].as_str().unwrap_or("");
                    if btype == "thinking" {
                        if let Some(t) = block["thinking"].as_str() {
                            reasoning.push_str(t);
                        }
                    } else if let Some(t) = block["text"].as_str() {
                        content.push_str(t);
                    }
                }
            }
            let usage = &json["usage"];
            let cached_tok = usage["cache_read_input_tokens"].as_u64().unwrap_or(0);
            let in_tok = usage["input_tokens"].as_u64().unwrap_or(0)
                + cached_tok
                + usage["cache_creation_input_tokens"].as_u64().unwrap_or(0);
            let out_tok = usage["output_tokens"].as_u64().unwrap_or(0);
            let cost = compute_cost(in_rate, cached_rate, out_rate, in_tok, cached_tok, out_tok);
            Ok(LlmResponse {
                content,
                reasoning_content: reasoning,
                usage: UsageMetrics {
                    provider: provider_id.to_string(),
                    model: model.to_string(),
                    role: role.to_string(),
                    input_tokens: in_tok,
                    cached_tokens: cached_tok,
                    output_tokens: out_tok,
                    latency_ms,
                    cost_usd: cost,
                },
            })
        }
        LlmProtocol::Gemini => {
            let mut content = String::new();
            if let Some(parts) = json["candidates"][0]["content"]["parts"].as_array() {
                for p in parts {
                    if let Some(t) = p["text"].as_str() {
                        content.push_str(t);
                    }
                }
            }
            let usage = &json["usageMetadata"];
            let in_tok = usage["promptTokenCount"].as_u64().unwrap_or(0);
            let cached_tok = usage["cachedContentTokenCount"].as_u64().unwrap_or(0);
            let out_tok = usage["candidatesTokenCount"].as_u64().unwrap_or(0);
            let cost = compute_cost(in_rate, cached_rate, out_rate, in_tok, cached_tok, out_tok);
            Ok(LlmResponse {
                content,
                reasoning_content: String::new(),
                usage: UsageMetrics {
                    provider: provider_id.to_string(),
                    model: model.to_string(),
                    role: role.to_string(),
                    input_tokens: in_tok,
                    cached_tokens: cached_tok,
                    output_tokens: out_tok,
                    latency_ms,
                    cost_usd: cost,
                },
            })
        }
    }
}

fn extract_stream_chunk(
    protocol: &LlmProtocol,
    json: &serde_json::Value,
    reasoning_key: &str,
) -> (Option<String>, Option<String>, Option<(u64, u64, u64)>) {
    match protocol {
        LlmProtocol::OpenaiChat => {
            let delta = &json["choices"][0]["delta"];
            let tok = delta["content"].as_str().map(|s| s.to_string());
            let reason = delta[reasoning_key].as_str().map(|s| s.to_string());
            let usage = if json["usage"].is_object() {
                let u = &json["usage"];
                let i = u["prompt_tokens"].as_u64().unwrap_or(0);
                let c = u["prompt_tokens_details"]["cached_tokens"]
                    .as_u64()
                    .or_else(|| u["prompt_cache_hit_tokens"].as_u64())
                    .unwrap_or(0);
                let o = u["completion_tokens"].as_u64().unwrap_or(0);
                Some((i, c, o))
            } else {
                None
            };
            (tok, reason, usage)
        }
        LlmProtocol::OpenaiResponses => {
            let ev_type = json["type"].as_str().unwrap_or("");
            let tok = if ev_type == "response.output_text.delta" {
                json["delta"].as_str().map(|s| s.to_string())
            } else {
                None
            };
            let usage = if ev_type == "response.completed" && json["response"]["usage"].is_object() {
                let u = &json["response"]["usage"];
                let i = u["input_tokens"].as_u64().unwrap_or(0);
                let c = u["input_tokens_details"]["cached_tokens"]
                    .as_u64()
                    .unwrap_or(0);
                let o = u["output_tokens"].as_u64().unwrap_or(0);
                Some((i, c, o))
            } else {
                None
            };
            (tok, None, usage)
        }
        LlmProtocol::AnthropicMessages => {
            let ev_type = json["type"].as_str().unwrap_or("");
            let tok = if ev_type == "content_block_delta"
                && json["delta"]["type"].as_str() == Some("text_delta")
            {
                json["delta"]["text"].as_str().map(|s| s.to_string())
            } else {
                None
            };
            let reason = if ev_type == "content_block_delta"
                && json["delta"]["type"].as_str() == Some("thinking_delta")
            {
                json["delta"]["thinking"].as_str().map(|s| s.to_string())
            } else {
                None
            };
            let usage = if ev_type == "message_start" && json["message"]["usage"].is_object() {
                let u = &json["message"]["usage"];
                let c = u["cache_read_input_tokens"].as_u64().unwrap_or(0);
                let i = u["input_tokens"].as_u64().unwrap_or(0)
                    + c
                    + u["cache_creation_input_tokens"].as_u64().unwrap_or(0);
                Some((i, c, 0))
            } else if ev_type == "message_delta" && json["usage"].is_object() {
                let o = json["usage"]["output_tokens"].as_u64().unwrap_or(0);
                Some((0, 0, o))
            } else {
                None
            };
            (tok, reason, usage)
        }
        LlmProtocol::Gemini => {
            let tok = json["candidates"][0]["content"]["parts"][0]["text"]
                .as_str()
                .map(|s| s.to_string());
            let usage = if json["usageMetadata"].is_object() {
                let u = &json["usageMetadata"];
                Some((
                    u["promptTokenCount"].as_u64().unwrap_or(0),
                    u["cachedContentTokenCount"].as_u64().unwrap_or(0),
                    u["candidatesTokenCount"].as_u64().unwrap_or(0),
                ))
            } else {
                None
            };
            (tok, None, usage)
        }
    }
}

pub fn compute_cost(
    in_rate: f64,
    cached_rate: f64,
    out_rate: f64,
    in_tok: u64,
    cached_tok: u64,
    out_tok: u64,
) -> f64 {
    let uncached = in_tok.saturating_sub(cached_tok);
    (uncached as f64 / 1_000_000.0) * in_rate
        + (cached_tok as f64 / 1_000_000.0) * cached_rate
        + (out_tok as f64 / 1_000_000.0) * out_rate
}
