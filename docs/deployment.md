# Deployment & Operations Guide

Novel Factory deploys as **one self-contained Docker container** (a single stripped Rust binary with the compiled React frontend embedded inside), exposing **1 HTTP port (`8080`)** and persisting all state in **1 mounted volume (`/data`)**.

## 1. Quickstart with Docker Compose

```bash
git clone https://github.com/YusenZhang0601/novel-factory.git
cd novel-factory

cp deploy/.env.example deploy/.env
# Edit deploy/.env and set at least one provider key (e.g. OPENCODE_GO_API_KEY)

docker compose -f deploy/docker-compose.yml up -d --build
```

Verify the service is healthy:

```bash
curl -s http://127.0.0.1:8080/api/v1/health
```

Open the Web Workbench at `http://<your-host>:8080/` and interactive OpenAPI documentation at `http://<your-host>:8080/docs`.

## 2. First-Boot Template Seeding & Hot Reload

On first startup, `entrypoint.sh` checks `/data/config/`:
- Missing prompt templates (`prompts/*.md`), Skills (`skills/*/SKILL.md`), genre packs (`genres/*.toml`), and `models.yaml` are copied non-destructively from `/opt/novel-factory/config-templates/`.
- Existing files in `/data/config/` are **never overwritten** on container upgrades.
- Edits made in `/data/config/` (or via the `/settings` UI) hot-reload automatically without restarting the container.

## 3. Security & Network Access

- **Private LAN / Tailscale default**: Leaving `NOVEL_FACTORY_API_KEY` empty runs without a login screen for frictionless private LAN/Tailscale access across desktop, tablet, and mobile.
- **Public or shared network**: Set a strong `NOVEL_FACTORY_API_KEY` in `deploy/.env` to enforce `Authorization: Bearer <token>` on `/api/v1/*`, and front the container with a TLS reverse proxy (Caddy, Nginx, or Traefik).
- **Non-root execution**: The container runs as UID/GID `1000` (`novelfactory`) by default. Adjust `PUID` / `PGID` in `deploy/.env` to match your NAS/host volume owner.

## 4. Backup, Disaster Recovery & Rebuildability

All creative assets live as human-readable plain files under `/data`:
- Back up `/data/config/`, `/data/books/*/canon/`, `/data/books/*/plans/`, `/data/books/*/manuscripts/`, `/data/books/*/events.jsonl`, and `/data/reference_library/` with `rsync`, `restic`, or NAS snapshots.
- `.derived/state.db` is purely an idempotent projection. If ever corrupted or excluded from backup, delete it and call:

```bash
curl -X POST http://127.0.0.1:8080/api/v1/books/<book_id>/rebuild-index
```

## 5. Native Windows Single-Binary Deployment (No Docker Required)

For Windows workstations (e.g. a home PC on your LAN), download `novel-factory-windows-x86_64.zip` from GitHub Releases (built natively via GitHub Actions `windows-latest`), extract to `C:\novel-factory\`, configure `.env`, and run `deploy\windows\install-service.ps1`. It registers a persistent Scheduled Task with `ExecutionTimeLimit = PT0S` (preventing Windows' 72-hour task kill), configures a Private/LAN Firewall rule for TCP `8080`, and locks `.env` permissions via `icacls`. See [`deploy/windows/README.md`](../deploy/windows/README.md) for full steps.

## 6. Decoupled Local Publishing (`mac-publisher`)

Keep platform login sessions off your server. On your local workstation, use `mac-publisher/nf_pub.py`:
1. `pull` finalized chapters with SHA-256 verification.
2. `sync-tomato` to prepare a clean **DRAFT-ONLY** payload (never clicks Publish).
3. Manually review and publish on your target platform.
4. `lock-published` to freeze the published chapter permanently as `published_frozen`.
