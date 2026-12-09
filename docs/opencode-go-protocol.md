# OpenCode Go Official Protocol Integration Guide

Novel Factory includes first-class, hot-reloadable support for **OpenCode Go** alongside direct DeepSeek, Gemini, Anthropic, OpenAI, and local Ollama providers. By default, all 7 pipeline roles (`planner`, `writer`, `critic`, `de_ai`, `extractor`, `deconstructor`, `world_tick`) route to **`opencode_go` / `deepseek-v4.1-flash`** (`openai_chat`); other providers and cross-model pairings remain optional hot-swappable presets in `/data/config/models.yaml`.

## 1. Family-Specific Inference Base URLs

OpenCode Go routes models by wire protocol family. Always pair each model ID with its recommended protocol and base URL:

| Provider Preset | `protocol` | `base_url` | Auth Header | Example Models |
|---|---|---|---|---|
| `opencode_go` | `openai_chat` | `https://opencode.ai/inference/go/openai/v1` | `Authorization: Bearer $OPENCODE_GO_API_KEY` | `deepseek-v4.1-flash`, `deepseek-v4-pro`, `glm-5.4`, `kimi-k3.1-pro`, `minimax-m4` |
| `opencode_go_responses` | `openai_responses` | `https://opencode.ai/inference/go/openai/v1` | `Authorization: Bearer $OPENCODE_GO_API_KEY` | `gpt-6-luna`, `gpt-5.6-luna`, `grok-4.7` |
| `opencode_go_anthropic` | `anthropic_messages` | `https://opencode.ai/inference/go/anthropic/v1` | `x-api-key: $OPENCODE_GO_API_KEY` | `claude-haiku-5-5`, `qwen4-max`, `qwen3.8-max`, `minimax-m4` |
| `opencode_go_google` | `gemini` | `https://opencode.ai/inference/go/google/v1beta` | `x-goog-api-key` | `gemini-4-argon` |

### Models Catalog URL

The live OpenCode Go model catalog is served at:

```text
GET https://opencode.ai/inference/go/v1/models
```

Note that appending `/models` directly to the inference base URL (`.../openai/v1/models`) returns `HTTP 404`. Configure `models_url` explicitly in `models.yaml`.

## 2. Mandatory Client Headers & Strict Provider Scoping

Per OpenCode Go official third-party harness guidelines:

1. **Honest Own `User-Agent`**:
   - Identify Novel Factory honestly (default: `novel-factory/0.1`).
   - Do not send a generic HTTP library UA, and never spoof the official OpenCode CLI User-Agent.
2. **Provider-Scoped `x-opencode-session`**:
   - Configure `session_header: "x-opencode-session"` **only** on `opencode_go*` provider profiles.
   - Novel Factory never attaches `x-opencode-session` globally and never leaks it to DeepSeek, OpenAI, Anthropic, Gemini, or Ollama profiles.
   - The header carries a **stable, opaque logical session ID** (for example scoped to a book/arc or chapter pipeline session) reused across primary drafting and auxiliary steps (critic, cut-diff, extraction) to preserve upstream routing affinity and KV prefix caching.
3. **Reasoning Field Separation & `reasoning_effort` Control**:
   - Models such as `deepseek-v4.1-flash`, `deepseek-v4-pro`, `glm-5.4`, and `kimi-k3.1-pro` emit chain-of-thought in `reasoning_content` (`reasoning_field: "reasoning_content"`).
   - Novel Factory strips `reasoning_content` cleanly before streaming prose into the editor or writing manuscripts to disk.
   - All 7 default roles configure `reasoning_effort: "none"` in `models.yaml` so interactive drafting, 3-branch forecasting, polishing, and extraction respond quickly without unbounded thinking loops; set `reasoning_effort: "low" | "medium" | "high"` per role via hot-reload whenever deeper reasoning is desired. The router automatically retries without `reasoning_effort` if an upstream returns HTTP 400 rejecting it.
4. **Deprecated `temperature` Handling**:
   - Newer Anthropic (`claude-haiku-5-5`) and OpenAI Responses (`gpt-6-luna`) models on OpenCode Go reject the `temperature` parameter with HTTP 400 (`deprecated` / `unsupported_parameter`).
   - Set `omit_temperature: true` on those role routes in `models.yaml` for zero-retry latency; the Rust LLM router also auto-retries without `temperature` if an upstream returns HTTP 400 mentioning `temperature`.

## 3. Prompt Cache & Usage Accounting

Novel Factory records exact provider-reported token counters per run:

- **OpenAI Chat**: `usage.prompt_tokens`, `usage.prompt_tokens_details.cached_tokens` (fallback `usage.prompt_cache_hit_tokens`), `usage.completion_tokens`.
- **OpenAI Responses**: `usage.input_tokens`, `usage.input_tokens_details.cached_tokens`, `usage.output_tokens`.
- **Anthropic Messages**: `usage.input_tokens`, `usage.cache_read_input_tokens`, `usage.cache_creation_input_tokens`, `usage.output_tokens`.

Always supply API keys via environment variables (`OPENCODE_GO_API_KEY` in `deploy/.env`). Never place raw keys in `models.yaml` or Git.
