# AGENTS.md — Novel Factory Operating Contract

> Scope: Public open-source repository `YusenZhang0601/novel-factory` (**AGPL-3.0**).
> Always read this file first before modifying code, templates, deployment scripts, or documentation.

## 1. Identity & Architecture

Novel Factory is a stateless, single-binary / single-container **World Evolution Simulation (`Fabula`) × Literary Narrative Camera (`Sjuzhet`)** workbench for long-form novels and high-density short stories.

- **Stateless Rust Kernel (`backend/`)**: Axum HTTP API + OpenAPI 3.1 (`/openapi.json`, `/docs`), append-only dual-timeline `events.jsonl` (`world_time` × `chapter_index` + `fsync`), idempotent SQLite WAL + FTS5 projection (`.derived/state.db`), deterministic world-law conservation solvers (No Look-Ahead, Spacetime Reachability CFL, Entity Liveness & Unique Item Conservation, 3-Layer Epistemic Secret Light-Cone, Chronology & Age Arithmetic, plus Rule 152 / Jargon formatting gates), Prefix-Cache dual-anchoring Context Pack assembler, and pluggable multi-protocol LLM router.
- **Dual-Surface Web UI (`frontend/`)**: React 19 + TypeScript + Tailwind workbench embedded into the Rust binary via `--features embed-frontend`, split cleanly into **Author Mode** (default `/`, `/books/:id/write`, `/books/:id/notes` — calm zero-jargon editorial studio backed by server-side persistent chapter tasks `/workspace-state` + `/tasks/{forecast,draft,polish,finalize}` and 1-click `POST /api/v1/books/{id}/chapters/{n}/quick-finalize`) and **Engine / Agent Console** (`/console/*` plus backward-compatible direct routes — full 7-page engineering workbench with `Co-Create` ↔ `Auto Cruise`, Context Pack inspection, dual-axis time-slider replay, branching forecasts, off-screen `WorldTick`, short-story workshop, and book deconstructor).
- **External Hot-Reloadable Craft (`/data/config/`)**: All literary craft (`models.yaml`, `prompts/*.md`, `skills/*/SKILL.md`, `genres/*.toml`, `book.toml`, `canon/*`) lives outside the compiled binary and hot-reloads with zero recompilation.

## 2. Authority Map

| Domain | Authoritative Location | Notes |
|---|---|---|
| Rust kernel, solvers, API, router | `backend/src/` | Core domain models in `models/`, replay & solvers in `world/`, HTTP routes in `api/`, LLM clients in `llm/` |
| Dual-citizen Web UI | `frontend/src/` | Built to `frontend/dist/` and embedded into release binaries |
| Hot-reload craft & config templates | `config-templates/` | `models.example.yaml`, `prompts/`, `skills/`, `genres/`, `book.example.toml`, example `canon/` |
| Container & native Windows deployment | `deploy/` | `docker-compose.yml`, `entrypoint.sh`, `.env.example`, `deploy/windows/` (`start-novel-factory.ps1`, `install-service.ps1`, `README.md`) |
| Decoupled thin-pointer publisher CLI | `mac-publisher/` | `nf_pub.py` (`pull`, draft-only `sync-tomato`, `lock-published` SHA-256 freeze receipt) |
| Architecture, protocol & ops docs | `docs/` & `README.md` | `docs/architecture.md`, `docs/opencode-go-protocol.md`, `docs/deployment.md` |
| Cross-platform CI & releases | `.github/workflows/ci-release.yml` | Builds & verifies `ubuntu-latest` and `windows-latest` artifacts + SHA256SUMS |

## 3. Hard Invariants (Never Violate)

1. **Public Repo Zero-Leak Hygiene (AGPL-3.0)**: Never commit real API keys, `.env` files, private LAN/Tailscale IPs, personal SSH usernames, machine-specific absolute home paths, or private novel manuscripts/book data into this repository. Keep all examples strictly generic.
2. **Default LLM Routing & OpenCode Go Protocol**:
   - All 7 default roles (`planner`, `writer`, `critic`, `de_ai`, `extractor`, `deconstructor`, `world_tick`) default to `opencode_go / deepseek-v4.1-flash` with `reasoning_effort: "none"` (preventing unbounded thinking latency/token burn while remaining hot-configurable per role via `models.yaml`, with HTTP 400 auto-retry fallback for providers that reject `temperature` or `reasoning_effort`).
   - Always send an honest `User-Agent` header matching the configured OpenCode Go protocol; strictly scope `x-opencode-session` to the `opencode_go` provider only (never leak it to third-party providers).
3. **Immutable-First Prefix-Cache Ordering**: Context Pack assembly must keep immutable layers first (craft constitution, world laws, static voice fingerprints, volume summary) before dynamic tail layers (arc window, chapter slice, FTS5 recalls, scene blueprint) to maximize KV cache reuse.
4. **Append-Only Truth & Idempotent Derived State**:
   - `events.jsonl` is the sole append-only source of truth; `.derived/state.db` (SQLite WAL + FTS5) is a pure rebuildable projection via `POST /api/v1/books/{id}/rebuild-index`.
   - Chapters frozen via `PUBLISH_LOCKED` (`published_frozen`) are immutable constitution: edits and reopens must reject with HTTP `409 Conflict`.
5. **Cross-Platform & Windows Runtime Discipline**:
   - Atomic file writes must use `replace_file_atomic_sync` (Windows-safe rename/replace semantics).
   - Native Windows Scheduled Task scripts must enforce `ExecutionTimeLimit = PT0S` (never default 72-hour auto-kill) and lock `.env` file ACLs to the service/owner account.
   - Never fabricate or commit cross-compiled binaries into Git; release artifacts are built natively on `ubuntu-latest` and `windows-latest` via GitHub Actions.
6. **Dual-Surface Ergonomics, Persistent Chapter Tasks & Dual-Citizen DOM Contract**:
   - **Author Mode (`/`, `/books/:id/write`, `/books/:id/notes`)** must remain strictly jargon-free for human writers (no raw `world_time`, `prefix_hash`, `events.jsonl`, raw `location_id` keys, or token/cache telemetry charts); long-running authoring actions (`forecast`, `draft`, `polish`, `finalize`) run as deduplicated, mutually-excluded server-side tasks (`/api/v1/books/{id}/chapters/{n}/workspace-state` + `/tasks/*`) so route switches and reloads never abort work or lose results, and finalization goes through atomic `quick-finalize` (with silent event extraction + `CHAPTER_SUMMARY` fallback and cancellation safety before commit).
   - Every interactive control across **both** Author Mode and `/console/*` must carry a stable `data-testid="nf-<module>-<action>"` and accessible `aria-label`, maintaining 1:1 parity with OpenAPI 3.1 endpoints.
7. **Draft-Only Publishing Safety**: `mac-publisher/` helpers may clean text, stage local drafts, and send `lock-published` SHA-256 receipts after human publication, but must **never** automate clicking an external platform's final Publish button.

## 4. Cold-Start Read Order & Verification Gates

Start here when picking up work:
1. Read this `AGENTS.md` and `README.md`.
2. Inspect `git status --short` and `git log -5 --oneline` to confirm baseline (`v0.2.1+` on `main`).
3. Dive into the specific authority directory from Section 2 (`docs/architecture.md` or `docs/opencode-go-protocol.md` before changing kernel/LLM code).

Run every applicable gate before committing or opening a PR:

```bash
# 1. Rust backend unit & integration tests (solvers, replay, API, atomic I/O)
cd backend && cargo test

# 2. Frontend TypeScript typecheck + production bundle
cd frontend && npm run typecheck && npm run build

# 3. Full release binary with embedded frontend
cd backend && cargo build --release --features embed-frontend

# 4. Pre-push zero-leak scan (must return empty)
git diff --cached | grep -Ei '(sk-[a-zA-Z0-9]{16,}|opencode_go_api_key=[^$]|192\.168\.|100\.(6[4-9]|[7-9][0-9]|1[01][0-9]|12[0-7])\.|BEGIN .*PRIVATE KEY)' || true
```

Tagging a release (`vX.Y.Z`) triggers `.github/workflows/ci-release.yml`, which must pass both `ubuntu-latest` and `windows-latest` builds and publish verified `SHA256SUMS`.
