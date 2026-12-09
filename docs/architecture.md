# Novel Factory — Architecture Overview

## 1. Core Philosophy: Fabula × Sjuzhet

Novel Factory separates **what actually happens in the world (Fabula)** from **how the literary camera shoots and edits it (Sjuzhet)**:

```mermaid
flowchart TB
    subgraph SIM["Fabula — Deterministic World Evolution Engine (Rust Kernel)"]
        IC["Static Initial & Boundary Conditions\nworld_laws.toml · locations.toml · factions/ · characters/"]
        EV["Append-Only Dual-Timeline Event Log (events.jsonl + fsync)\nworld_time × chapter_index · 10 atomic event types"]
        INV["5 Deterministic World-Law Conservation Solvers (ms, zero LLM)\n1. No Look-Ahead  2. CFL Reachability  3. Liveness & Item Conservation\n4. Epistemic Light-Cone  5. Chronology & Age Arithmetic"]
        IC --> EV --> INV
    end

    subgraph CAM["Sjuzhet — Hot-Reloadable Literary Craft Layer (/data/config)"]
        CRAFT["External Prompts (.md) · Agent Skills (SKILL.md) · Genres (.toml)\nChronological / Flashback / Intercut / Parallel POV Camera\nSepia 3-Pass Cross-Model Critic · Adversarial Cut Diff"]
    end

    INV -->|"Physical slice at (world_time, pov, location)"| CAM
    CAM -->|"Post-chapter delta extraction + verified atomic commit"| EV
```

## 2. Four Engineering Invariants

1. **Minimal Immutable Kernel, Externalized Craft**: The Rust binary holds invariant infrastructure (append-only `fsync` logs, SQLite WAL + FTS5 idempotent projections, 5 conservation solvers, Prefix-Cache context packer, multi-protocol LLM router, OpenAPI/SSE gateway, embedded static UI). Prompts, Skills, Genres, Book rules, and Model routes live in `/data` and hot-reload via filesystem notifications.
2. **Unidirectional Dataflow & Crash Safety**: Immutable raw artifacts (`canon/`, `events.jsonl`, `manuscripts/`) flow into an idempotent SQLite projection (`.derived/state.db`, `WAL` + `synchronous=FULL`). Deleting `state.db` and running `POST /api/v1/books/{id}/rebuild-index` reproduces the exact index deterministically.
3. **Prefix-Cache Dual Anchoring**: Every prompt assembly places immutable artifacts first (`[immutable_prefix]`: craft constitution, world laws, static character voice fingerprints, volume summary) and per-chapter mutable state at the tail (`[dynamic_suffix]`: arc summary, rolling 3-chapter window, previous tail, world slice, FTS5 recalls, scene blueprint).
4. **Dual-Citizen Human & Agent UX with Persistent Chapter Tasks**: The UI separates **Author Mode** (`/`, `/books/:id/write`, `/books/:id/notes` — zero engineering jargon) from the **Engine / Agent Console** (`/console/*`). Long-running authoring operations (`forecast`, `draft`, `polish`, `finalize`) run as deduplicated, mutually-excluded server-side tasks (`/api/v1/books/{id}/chapters/{n}/workspace-state` + `/tasks/*`) so route switches and page reloads never interrupt generation or drop results. Every view exposes deterministic RESTful URLs, `data-testid="nf-<module>-<action>"`, explicit `aria-label` / `data-state` attributes, zero hover-only hidden controls, and 1:1 OpenAPI 3.1 endpoints at `/openapi.json` and `/docs`.

## 3. Five Deterministic World-Law Conservation Solvers

Running in milliseconds at zero LLM cost before any chapter finalization:

| Solver | Invariant Enforced | Severity |
|---|---|---|
| **1. No Look-Ahead** | Concepts or institutions with `effective_time > t_N` or `effective_chapter > N` cannot appear prematurely. | Blocking |
| **2. Spacetime Reachability (CFL)** | Dijkstra shortest-path travel hours on `locations.toml` must not exceed elapsed `delta world_time`. | Blocking |
| **3. Entity Liveness & Item Conservation** | Dead/imprisoned characters cannot appear after their death/imprisonment timestamp; unique items cannot have two simultaneous holders. | Blocking |
| **4. Epistemic Light-Cone** | Tracks `author_truth` / `reader_known` / `char_known` secrets and flags characters referencing unknown secrets or violating message propagation speed. | Blocking |
| **5. Chronology, Age & Prose Guards** | Deterministic age calculation (exact years or `nominal_sui` 虚岁), word count bounds, Rule-152 zero blank lines, degeneration detection, and forbidden terms; plus Advisory sentence-length-spread (`std >= 6.0`), AI-cliché scan, POV window ratio, and Strand gap checks. | Blocking / Advisory |

## 4. `/data` Volume Layout

```text
/data/
├── config/
│   ├── models.yaml               # External provider & role routing (env var refs only)
│   ├── prompts/*.md              # 11 hot-reloaded pipeline prompt templates
│   ├── skills/*/SKILL.md         # Standard Agent Skills (sepia-deai, webnovel-craft, etc.)
│   └── genres/*.toml             # Genre craft packs
├── reference_library/
│   └── {ref_id}/                 # Isolated book deconstruction reports & FTS5 chunks
└── books/
    └── {book_id}/
        ├── book.toml             # Per-book rules & red lines
        ├── compass.md            # Long-form compass or short-story core
        ├── canon/                # world_laws.toml, locations.toml, factions/, characters/, style_bible.md
        ├── plans/                # Volumes, arcs, blueprints, branch forecasts, world ticks
        ├── manuscripts/          # 100% pure ch001.md .. chNNN.md (zero metadata comments)
        ├── events.jsonl          # Append-only fsync dual-timeline fact log
        ├── runs/                 # Auditable LLM run logs, diffs, token & cache accounting
        └── .derived/state.db     # Rebuildable SQLite WAL + FTS5 projection
```
