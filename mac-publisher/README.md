# Novel Factory — Local Thin-Pointer Publisher (`mac-publisher`)

This toolkit physically decouples **creative authoring & world simulation** (running in a single Docker container on your NAS/server) from **platform publishing** (running on your local Mac/desktop).

## Why Thin-Pointer Decoupling?

- Your server owns the immutable canon (`canon/`, `events.jsonl`, `manuscripts/`) and never touches platform cookies or browser sessions.
- Your local publishing folder holds only a thin pointer config (`.novel-factory.yaml`) and temporary pulled drafts.
- Once a chapter goes live on a platform, `lock-published` sends a verified **UTF-8 SHA-256 receipt** back to Novel Factory, permanently freezing that chapter as `published_frozen` so no AI pipeline can ever overwrite published canon.

## Quickstart

```bash
cp config.example.yaml .novel-factory.yaml
# Edit server_url (your LAN/Tailscale URL) and book_id

# 1. Inspect finalized chapters waiting to be published
python3 nf_pub.py queue

# 2. Pull pure finalized chapters (verifies SHA-256 & zero markup pollution)
python3 nf_pub.py pull

# 3. Prepare a safe DRAFT-ONLY Tomato payload (optionally copy clean body to clipboard)
python3 nf_pub.py sync-tomato --chapter 105 --copy-body

# 4. After YOU manually review and click Publish on the platform, freeze canon:
python3 nf_pub.py lock-published --chapter 105 --platform tomato
```

## Hard Safety Boundary (Human-in-the-Loop)

`sync-tomato` is strictly **DRAFT-ONLY**:
- It strips Markdown headers, verifies zero stray markup or comment blocks, checks character count, and prepares a clean draft payload + optional clipboard copy.
- It **NEVER** clicks `Publish`, `Submit`, or `Confirm` on any external publishing platform. Final review and publication remain an explicit human action.
- `lock-published` enforces byte-level integrity: if the remote chapter text changed after `pull`, the server returns `HTTP 409 Conflict` and refuses to freeze mismatched content.

## LAN & VPN/TUN Reliability

- `nf_pub.py` prefers IPv4 over IPv6 and bypasses HTTP proxies for `.local` / RFC1918 LAN URLs, avoiding macOS mDNS IPv6 SYN stalls.
- If a system VPN/TUN interface still captures LAN traffic, set `network_interface: "en0"` in `.novel-factory.yaml` (or pass `--interface en0` / `NOVEL_FACTORY_INTERFACE=en0`).
