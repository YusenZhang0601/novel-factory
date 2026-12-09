# Novel Factory

> **World Evolution Simulation (Fabula) × Literary Narrative Camera (Sjuzhet)**
>
> A stateless, single-container Rust + React workbench for writing long-form novels and high-density short stories with deterministic world-law verification, hot-reloaded craft skills, cross-model de-AI critique, and Human/Agent dual-citizen UX.

[![License: AGPL v3](https://img.shields.io/badge/License-AGPLv3-blue.svg)](LICENSE)

---

## Architecture Highlights

- **Deterministic World-Law Solver (Rust Kernel)**:
  - Models any fictional world (historical intrigue, xianxia/xuanhuan, sci-fi, urban) via plain-text static canon (`world_laws.toml`, `locations.toml`, `factions/`, `characters/`, `style_bible.md`) and an **append-only dual-timeline `events.jsonl`** (`world_time` × `chapter_index` + `fsync`).
  - Runs **5 millisecond-level deterministic conservation solvers** before chapter finalization:
    1. **No Look-Ahead** (blocks premature institutions/concepts before their `effective_time` / `effective_chapter`)
    2. **Spacetime Reachability (CFL)** (Dijkstra shortest-path travel-time check across `locations.toml`)
    3. **Entity Liveness & Unique Item Conservation** (prevents dead characters reappearing or unique items duplicating)
    4. **Epistemic Light-Cone** (`author_truth` / `reader_known` / `char_known` secret propagation matrix)
    5. **Chronology & Age Arithmetic** (exact age / nominal `虚岁` calculation, including zero-contradiction flashbacks)
  - Idempotent **SQLite WAL + FTS5** projection (`.derived/state.db`) that can be deleted and rebuilt 100% deterministically at any time.
- **Hot-Reloadable External Literary Craft (`/data/config/`)**:
  - Change prompts (`prompts/*.md`), Agent Skills (`skills/*/SKILL.md` — including `sepia-deai`, `webnovel-craft`, `book-deconstructor`), genre packs (`genres/*.toml`), book rules (`book.toml`), and LLM routing (`models.yaml`) with **zero recompilation**.
- **Prefix-Cache Dual-Anchoring & OpenCode Go Native Support**:
  - Assembles context strictly from immutable prefix (craft constitution, world laws, static voice fingerprints, volume summary) to dynamic tail (arc window, chapter slice, FTS5 recalls, scene blueprint) to maximize KV cache hit rate.
  - Pluggable multi-protocol LLM router defaulting all 7 roles to **OpenCode Go (`opencode_go` / `deepseek-v4.1-flash`)** with honest `User-Agent` and strictly provider-scoped `x-opencode-session`, plus optional presets for OpenCode Go Responses/Anthropic, DeepSeek, Gemini, Anthropic, OpenAI, and local Ollama.
- **Immune System, Sepia 3-Pass Critique & Adversarial Cut**:
  - Runs **Sepia 3-Pass narrative diagnosis** (Architecture → Discourse Rhythm & Chinese sentence-length spread → Character Voice & OOC guard) plus **Adversarial Cut Diff** (surgical 300–500 char tightening with hunk-by-hunk accept/reject), defaulting to `opencode_go / deepseek-v4.1-flash` with optional cross-model critic routing in `models.yaml`.
- **Dual-Surface UX — Author Mode (`/`) × Engine / Agent Console (`/console/*`)**:
  - **Author Mode (Default `/`)**: A calm, warm-paper editorial studio designed for human authors with zero engineering jargon — clean Bookshelf (`/`), serene distraction-free Write & Read workspace (`/books/:id/write`, `/books/:id/write/:n`) featuring server-side persistent chapter tasks (`/workspace-state` + `/tasks/{forecast,draft,polish,finalize}` so route switches and reloads never interrupt work or drop results), 3-branch story cards, human-friendly continuity health drawer, 1-click tightening diff, inline selection revision, and 1-click **Quick Finalize** (`POST /api/v1/books/{id}/chapters/{n}/quick-finalize`), plus plain-language Story Notes (`/books/:id/notes`: Characters, Open Foreshadows, Story Compass).
  - **Engine & Agent Console (`/console/*`)**: Full engineering workbench preserving all 7 advanced views (Bookshelf/Import/Usage, Rolling Planner & WorldTick, 3-Pane Studio with Context Pack & raw Event Delta commit, Dual-Axis World Simulation Slider & Secret Matrix, Short-Story Workshop, Book Deconstructor, Hot-Reload Settings) with backward-compatible direct routes, 100% `data-testid="nf-<module>-<action>"` / `aria-label` DOM contract across both surfaces, and 1:1 **OpenAPI 3.1** (`/openapi.json` & `/docs`).
- **Single-Container Docker × Decoupled Local Publisher**:
  - Ships as **1 Docker container** (~30–40 MB runtime, port `8080`, volume `/data`).
  - Optional [`mac-publisher/`](mac-publisher/README.md) thin-pointer CLI pulls pure finalized chapters locally, prepares safe **draft-only** payloads (never clicks Publish), and returns verified SHA-256 receipts to freeze live chapters as immutable `published_frozen` canon.

---

## Quickstart (Docker)

```bash
git clone https://github.com/YusenZhang0601/novel-factory.git
cd novel-factory

cp deploy/.env.example deploy/.env
# Add at least one LLM provider key (e.g. OPENCODE_GO_API_KEY or DEEPSEEK_API_KEY)

docker compose -f deploy/docker-compose.yml up -d --build
```

- **Web Workbench**: `http://127.0.0.1:8080/`
- **OpenAPI Docs**: `http://127.0.0.1:8080/docs`
- **Health Check**: `http://127.0.0.1:8080/api/v1/health`

---

## Repository Structure

```text
novel-factory/
├── backend/              # Stateless Rust kernel (Axum, SQLite WAL+FTS5, 5 conservation solvers, LLM router)
├── frontend/             # Dual-citizen React 19 + TypeScript + Tailwind workbench
├── config-templates/     # Hot-reloaded models.example.yaml, prompts/, skills/, genres/, book & canon examples
├── deploy/               # Single-container docker-compose.yml, entrypoint.sh, .env.example, and deploy/windows/ native service scripts
├── mac-publisher/        # Thin-pointer local publisher CLI (pull, draft-only sync-tomato, lock-published)
├── docs/                 # Architecture, OpenCode Go protocol spec, and deployment guides
├── .github/workflows/    # Linux + Windows CI and tagged release binary pipeline (ci-release.yml)
├── AGENTS.md             # Agent operating contract, authority map, hard invariants, and verification gates
├── Dockerfile            # Multi-stage Node 22 -> Rust (embed-frontend) -> Debian bookworm-slim
└── LICENSE               # GNU Affero General Public License v3.0 (AGPL-3.0)
```

---

## Documentation

- [Agent Operating Contract & Verification Gates](AGENTS.md)
- [Architecture & World-Law Conservation Solvers](docs/architecture.md)
- [OpenCode Go Official Protocol Guide](docs/opencode-go-protocol.md)
- [Docker Deployment & Disaster Recovery](docs/deployment.md)
- [Native Windows Deployment (`deploy/windows`)](deploy/windows/README.md)
- [Local Thin-Pointer Publisher (`mac-publisher`)](mac-publisher/README.md)

---

## License

This project is licensed under the **GNU Affero General Public License v3.0 (AGPL-3.0)** — see [LICENSE](LICENSE) for full terms.
