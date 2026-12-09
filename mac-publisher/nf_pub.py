#!/usr/bin/env python3
"""Novel Factory — Thin-Pointer Local Publisher Bridge (nf_pub.py).

Decouples remote Novel Factory authoring from local platform publishing:
  1. `queue`          List finalized chapters ready for publication.
  2. `pull`           Download pure finalized chapters + SHA-256 receipts.
  3. `sync-tomato`    Safe DRAFT-ONLY formatting & clipboard/payload prep.
                      NEVER clicks Publish or Submit on any external platform.
  4. `lock-published` Send verified SHA-256 receipt back to freeze a chapter
                      permanently as `published_frozen`.

Uses Python 3 standard library only (zero third-party runtime dependencies).
"""

from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import http.client
import ipaddress
import json
import os
import re
import shutil
import socket
import subprocess
import sys
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any

DEFAULT_CONFIG_NAMES = (".novel-factory.yaml", "config.yaml")
POLLUTION_PATTERN = re.compile(r"<!--\s*GRAPH-LINKS", re.IGNORECASE)


def parse_simple_yaml(text: str) -> dict[str, Any]:
    """Parse flat key: value YAML without requiring PyYAML."""
    try:
        import yaml  # type: ignore

        loaded = yaml.safe_load(text)
        return loaded if isinstance(loaded, dict) else {}
    except ImportError:
        pass

    result: dict[str, Any] = {}
    for raw_line in text.splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#") or ":" not in line:
            continue
        key, val = line.split(":", 1)
        key = key.strip()
        val = val.strip()
        if not val:
            result[key] = ""
            continue
        if (val.startswith('"') and val.endswith('"')) or (
            val.startswith("'") and val.endswith("'")
        ):
            val = val[1:-1]
        elif "#" in val:
            val = val.split("#", 1)[0].strip()
        if val.lower() in ("true", "false"):
            result[key] = val.lower() == "true"
        else:
            result[key] = val
    return result


def load_config(config_path: str | None) -> dict[str, Any]:
    candidates: list[Path] = []
    if config_path:
        candidates.append(Path(config_path))
    else:
        for name in DEFAULT_CONFIG_NAMES:
            candidates.append(Path.cwd() / name)
            candidates.append(Path(__file__).resolve().parent / name)

    for path in candidates:
        if path.is_file():
            cfg = parse_simple_yaml(path.read_text(encoding="utf-8"))
            cfg["_config_path"] = str(path)
            return cfg
    return {}


def sha256_text(text: str) -> str:
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def _create_ipv4_first_connection(
    address: tuple[str, int],
    timeout: float = 30.0,
    source_address: tuple[str, int] | None = None,
) -> socket.socket:
    """Connect preferring IPv4 over IPv6 to avoid macOS mDNS `.local` IPv6 SYN stalls."""
    host, port = address
    infos = socket.getaddrinfo(host, port, 0, socket.SOCK_STREAM)
    # Sort IPv4 (AF_INET) entries before IPv6 (AF_INET6) so LAN `.local` hosts connect immediately.
    infos.sort(key=lambda item: 0 if item[0] == socket.AF_INET else 1)
    last_err: OSError | None = None
    per_addr_timeout = min(timeout, 5.0) if len(infos) > 1 else timeout
    for family, socktype, proto, _, sockaddr in infos:
        sock: socket.socket | None = None
        try:
            sock = socket.socket(family, socktype, proto)
            sock.settimeout(per_addr_timeout)
            if source_address:
                sock.bind(source_address)
            sock.connect(sockaddr)
            sock.settimeout(timeout)
            return sock
        except OSError as exc:
            last_err = exc
            if sock is not None:
                sock.close()
    if last_err is not None:
        raise last_err
    raise OSError(f"Unable to resolve address {host}:{port}")


class _IPv4PreferredHTTPConnection(http.client.HTTPConnection):
    def connect(self) -> None:
        self.sock = _create_ipv4_first_connection(
            (self.host, self.port),
            self.timeout if self.timeout is not None else 30.0,
            self.source_address,
        )
        if self._tunnel_host:
            self._tunnel()


class _IPv4PreferredHTTPHandler(urllib.request.HTTPHandler):
    def http_open(self, req: urllib.request.Request) -> Any:
        return self.do_open(_IPv4PreferredHTTPConnection, req)


def _is_lan_or_local_url(url: str) -> bool:
    host = (urllib.parse.urlparse(url).hostname or "").lower()
    if not host:
        return False
    if host == "localhost" or host.endswith(".local"):
        return True
    try:
        addr = ipaddress.ip_address(host)
        return addr.is_private or addr.is_loopback or addr.is_link_local
    except ValueError:
        return False


class NovelFactoryClient:
    def __init__(
        self,
        server_url: str,
        api_key: str = "",
        timeout: int = 30,
        interface: str = "",
    ) -> None:
        self.base = server_url.rstrip("/")
        self.api_key = api_key
        self.timeout = timeout
        self.interface = interface.strip()

    def _request_via_curl_interface(
        self,
        method: str,
        url: str,
        headers: dict[str, str],
        data: bytes | None,
    ) -> dict[str, Any]:
        curl_bin = shutil.which("curl")
        if not curl_bin:
            raise RuntimeError("`--interface` requires `curl` to be available on PATH.")
        cmd = [
            curl_bin,
            "-sS",
            "--interface",
            self.interface,
            "--max-time",
            str(self.timeout),
            "-X",
            method,
            "-w",
            "\n%{http_code}",
        ]
        for k, v in headers.items():
            cmd.extend(["-H", f"{k}: {v}"])
        if data is not None:
            cmd.extend(["--data-binary", "@-"])
        cmd.append(url)
        proc = subprocess.run(
            cmd,
            input=data,
            capture_output=True,
            check=False,
        )
        if proc.returncode != 0:
            err = proc.stderr.decode("utf-8", errors="replace").strip()
            raise RuntimeError(f"Connection error for {url} (interface={self.interface}): {err}")
        out = proc.stdout.decode("utf-8", errors="replace")
        body, _, status_str = out.rpartition("\n")
        try:
            status = int(status_str.strip())
        except ValueError as exc:
            raise RuntimeError(f"Unexpected HTTP status from curl for {url}: {out[:200]}") from exc
        if status >= 400:
            raise RuntimeError(f"HTTP {status} {method} {url}: {body}")
        return json.loads(body) if body.strip() else {}

    def _request(
        self, method: str, path: str, payload: dict[str, Any] | None = None
    ) -> dict[str, Any]:
        url = f"{self.base}{path}"
        headers = {
            "Accept": "application/json",
            "User-Agent": "novel-factory-publisher/0.2",
        }
        data: bytes | None = None
        if payload is not None:
            data = json.dumps(payload, ensure_ascii=False).encode("utf-8")
            headers["Content-Type"] = "application/json"
        if self.api_key:
            headers["Authorization"] = f"Bearer {self.api_key}"

        if self.interface:
            return self._request_via_curl_interface(method, url, headers, data)

        req = urllib.request.Request(url, data=data, headers=headers, method=method)
        handlers: list[Any] = [_IPv4PreferredHTTPHandler()]
        if _is_lan_or_local_url(url):
            handlers.append(urllib.request.ProxyHandler({}))
        opener = urllib.request.build_opener(*handlers)
        try:
            with opener.open(req, timeout=self.timeout) as resp:
                raw = resp.read().decode("utf-8")
                return json.loads(raw) if raw.strip() else {}
        except urllib.error.HTTPError as exc:
            body = exc.read().decode("utf-8", errors="replace")
            raise RuntimeError(f"HTTP {exc.code} {method} {path}: {body}") from exc
        except urllib.error.URLError as exc:
            raise RuntimeError(f"Connection error for {url}: {exc.reason}") from exc

    def publish_queue(self, book_id: str) -> list[dict[str, Any]]:
        bid = urllib.parse.quote(book_id, safe="")
        data = self._request("GET", f"/api/v1/books/{bid}/publish-queue")
        return list(data.get("chapters", []))

    def get_chapter(self, book_id: str, chapter_num: int) -> dict[str, Any]:
        bid = urllib.parse.quote(book_id, safe="")
        return self._request("GET", f"/api/v1/books/{bid}/chapters/{chapter_num}")

    def lock_published(
        self,
        book_id: str,
        chapter_num: int,
        platform: str,
        published_at: str,
        content_sha256: str,
        external_url: str | None = None,
    ) -> dict[str, Any]:
        bid = urllib.parse.quote(book_id, safe="")
        body: dict[str, Any] = {
            "platform": platform,
            "published_at": published_at,
            "content_sha256": content_sha256,
        }
        if external_url:
            body["external_url"] = external_url
        return self._request(
            "POST", f"/api/v1/books/{bid}/chapters/{chapter_num}/lock-published", body
        )


def resolve_runtime(args: argparse.Namespace) -> tuple[NovelFactoryClient, str, Path, str]:
    cfg = load_config(args.config)
    server_url = (
        args.server
        or os.environ.get("NOVEL_FACTORY_URL")
        or str(cfg.get("server_url", "")).strip()
    )
    if not server_url:
        raise SystemExit(
            "Error: server_url not configured. Pass --server, set NOVEL_FACTORY_URL, "
            "or create .novel-factory.yaml from config.example.yaml."
        )

    book_id = args.book or str(cfg.get("book_id", "")).strip()
    if not book_id:
        raise SystemExit("Error: book_id not configured. Pass --book or set book_id in config.")

    api_key_env = str(cfg.get("api_key_env", "NOVEL_FACTORY_API_KEY")).strip()
    api_key = os.environ.get(api_key_env, "") if api_key_env else ""

    staging_dir = Path(args.staging_dir or str(cfg.get("staging_dir", "./staging"))).expanduser()
    platform = str(getattr(args, "platform", None) or cfg.get("platform", "tomato")).strip()
    interface = (
        getattr(args, "interface", None)
        or os.environ.get("NOVEL_FACTORY_INTERFACE")
        or str(cfg.get("network_interface", "")).strip()
    )

    return (
        NovelFactoryClient(server_url, api_key=api_key, interface=interface),
        book_id,
        staging_dir,
        platform,
    )


def load_manifest(staging_dir: Path) -> dict[str, Any]:
    path = staging_dir / "manifest.json"
    if path.is_file():
        return json.loads(path.read_text(encoding="utf-8"))
    return {"chapters": {}}


def atomic_write_text(target: Path, text: str) -> None:
    """Crash-safe atomic write: write temp file, flush + fsync, then os.replace."""
    target.parent.mkdir(parents=True, exist_ok=True)
    tmp = target.with_name(f"{target.name}.tmp")
    with open(tmp, "w", encoding="utf-8") as fh:
        fh.write(text)
        fh.flush()
        os.fsync(fh.fileno())
    os.replace(tmp, target)


def save_manifest(staging_dir: Path, manifest: dict[str, Any]) -> None:
    target = staging_dir / "manifest.json"
    atomic_write_text(target, json.dumps(manifest, ensure_ascii=False, indent=2) + "\n")


def parse_chapter_range(spec: str | None) -> list[int]:
    if not spec:
        return []
    nums: list[int] = []
    for part in spec.split(","):
        part = part.strip()
        if not part:
            continue
        if "-" in part:
            lo_s, hi_s = part.split("-", 1)
            lo, hi = int(lo_s), int(hi_s)
            if lo > hi:
                raise SystemExit(f"Invalid chapter range: {part}")
            nums.extend(range(lo, hi + 1))
        else:
            nums.append(int(part))
    return sorted(set(nums))


def cmd_queue(args: argparse.Namespace) -> int:
    client, book_id, _, _ = resolve_runtime(args)
    chapters = client.publish_queue(book_id)
    if not chapters:
        print(f"No finalized chapters waiting in publish queue for book '{book_id}'.")
        return 0

    print(f"Publish queue for '{book_id}' ({len(chapters)} finalized chapter(s)):")
    for ch in chapters:
        idx = ch.get("chapter_index")
        title = ch.get("title", "")
        words = ch.get("word_count", 0)
        digest = str(ch.get("sha256", ""))[:12]
        print(f"  ch{int(idx):03d} | {words:>5} chars | sha256:{digest} | {title}")
    return 0


def cmd_pull(args: argparse.Namespace) -> int:
    client, book_id, staging_dir, _ = resolve_runtime(args)
    target_nums = parse_chapter_range(args.chapters)
    if not target_nums:
        queue = client.publish_queue(book_id)
        target_nums = [int(c["chapter_index"]) for c in queue]

    if not target_nums:
        print(f"Nothing to pull for book '{book_id}'.")
        return 0

    staging_dir.mkdir(parents=True, exist_ok=True)
    manifest = load_manifest(staging_dir)

    pulled = 0
    for num in target_nums:
        detail = client.get_chapter(book_id, num)
        meta = detail.get("meta", {})
        status = str(meta.get("status", "draft"))
        if status != "finalized" and not args.allow_non_finalized:
            print(
                f"SKIP ch{num:03d}: status is '{status}' (expected 'finalized'; "
                "pass --allow-non-finalized to pull read-only copy)."
            )
            continue

        content = str(detail.get("content", ""))
        if POLLUTION_PATTERN.search(content):
            raise SystemExit(
                f"ABORT ch{num:03d}: detected legacy GRAPH-LINKS comment pollution in manuscript!"
            )

        local_sha = sha256_text(content)
        remote_sha = str(meta.get("sha256", ""))
        if remote_sha and local_sha != remote_sha:
            raise SystemExit(
                f"ABORT ch{num:03d}: SHA-256 mismatch (local={local_sha} vs remote={remote_sha})."
            )

        out_file = staging_dir / f"ch{num:03d}.md"
        atomic_write_text(out_file, content)

        manifest.setdefault("chapters", {})[str(num)] = {
            "book_id": book_id,
            "chapter_index": num,
            "title": meta.get("title", ""),
            "status": status,
            "word_count": meta.get("word_count", len(content)),
            "sha256": local_sha,
            "file": out_file.name,
            "pulled_at": dt.datetime.now(dt.timezone.utc).isoformat(),
        }
        pulled += 1
        print(f"PULLED ch{num:03d} -> {out_file} (sha256:{local_sha[:12]})")

    save_manifest(staging_dir, manifest)
    print(f"Done. Pulled {pulled} chapter(s) into {staging_dir}.")
    return 0


def split_title_and_body(raw_md: str, fallback_title: str) -> tuple[str, str]:
    lines = raw_md.replace("\r\n", "\n").split("\n")
    title = fallback_title.strip()
    body_start = 0
    for i, line in enumerate(lines):
        stripped = line.strip()
        if not stripped:
            continue
        if stripped.startswith("#"):
            title = stripped.lstrip("#").strip() or title
            body_start = i + 1
        break
    body_lines = [ln.rstrip() for ln in lines[body_start:]]
    while body_lines and not body_lines[0].strip():
        body_lines.pop(0)
    while body_lines and not body_lines[-1].strip():
        body_lines.pop()
    return title, "\n".join(body_lines)


def cmd_sync_tomato(args: argparse.Namespace) -> int:
    """SAFE DRAFT-ONLY preparation helper for Tomato Writer (番茄作家后台).

    Strictly prepares verified clean title + body payload and optional clipboard copy.
    NEVER clicks Publish, Submit, or Confirm in any browser or API.
    """
    _, book_id, staging_dir, _ = resolve_runtime(args)
    num = int(args.chapter)
    manifest = load_manifest(staging_dir)
    entry = manifest.get("chapters", {}).get(str(num), {})

    chapter_file = Path(args.file) if args.file else (staging_dir / f"ch{num:03d}.md")
    if not chapter_file.is_file():
        raise SystemExit(
            f"Error: staged chapter file not found: {chapter_file}. Run `pull` first."
        )

    raw_text = chapter_file.read_text(encoding="utf-8")
    if POLLUTION_PATTERN.search(raw_text):
        raise SystemExit("ABORT: manuscript contains forbidden GRAPH-LINKS markup.")

    content_sha = sha256_text(raw_text)
    title, plain_body = split_title_and_body(raw_text, entry.get("title", f"第{num}章"))
    char_count = len(re.sub(r"\s+", "", plain_body))

    draft_payload = {
        "mode": "DRAFT_ONLY_NEVER_AUTO_PUBLISH",
        "platform": "tomato",
        "book_id": book_id,
        "chapter_index": num,
        "title": title,
        "char_count_no_ws": char_count,
        "content_sha256": content_sha,
        "body": plain_body,
        "prepared_at": dt.datetime.now(dt.timezone.utc).isoformat(),
    }

    payload_path = staging_dir / f"ch{num:03d}.tomato-draft.json"
    atomic_write_text(
        payload_path, json.dumps(draft_payload, ensure_ascii=False, indent=2) + "\n"
    )

    print(f"[DRAFT-ONLY] Prepared Tomato draft payload: {payload_path}")
    print(f"  Chapter : ch{num:03d} — {title}")
    print(f"  Length  : {char_count} non-whitespace chars")
    print(f"  SHA-256 : {content_sha}")

    if args.copy_body:
        pbcopy = shutil.which("pbcopy")
        if not pbcopy:
            print("Warning: `pbcopy` not found on PATH; skipping clipboard copy.")
        else:
            subprocess.run([pbcopy], input=plain_body.encode("utf-8"), check=True)
            print("  Copied clean chapter body to system clipboard (`pbcopy`).")

    print("")
    print("SAFETY BOUNDARY (Human-in-the-Loop):")
    print("  1. Paste title & body into Tomato Writer draft editor and save as DRAFT.")
    print("  2. Manually review formatting, title, and schedule in the platform UI.")
    print("  3. Click Publish YOURSELF after final inspection.")
    print(
        f"  4. After publishing, lock chapter as immutable canon:\n"
        f"     python3 nf_pub.py lock-published --chapter {num} --platform tomato"
    )
    return 0


def cmd_lock_published(args: argparse.Namespace) -> int:
    client, book_id, staging_dir, platform = resolve_runtime(args)
    num = int(args.chapter)
    chapter_file = Path(args.file) if args.file else (staging_dir / f"ch{num:03d}.md")
    if not chapter_file.is_file():
        raise SystemExit(f"Error: chapter file not found: {chapter_file}. Pass --file or run pull.")

    raw_text = chapter_file.read_text(encoding="utf-8")
    digest = sha256_text(raw_text)
    published_at = args.published_at or dt.datetime.now(dt.timezone.utc).isoformat()

    resp = client.lock_published(
        book_id=book_id,
        chapter_num=num,
        platform=platform,
        published_at=published_at,
        content_sha256=digest,
        external_url=args.url,
    )

    manifest = load_manifest(staging_dir)
    ch_entry = manifest.setdefault("chapters", {}).setdefault(str(num), {})
    ch_entry["status"] = resp.get("status", "published_frozen")
    ch_entry["locked_platform"] = platform
    ch_entry["published_at"] = published_at
    ch_entry["locked_sha256"] = resp.get("sha256", digest)
    if args.url:
        ch_entry["external_url"] = args.url
    save_manifest(staging_dir, manifest)

    print(
        f"LOCKED ch{num:03d} as '{ch_entry['status']}' on platform '{platform}' "
        f"(sha256:{digest[:12]})."
    )
    return 0


def build_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(
        prog="nf_pub.py",
        description="Novel Factory thin-pointer local publisher bridge (draft-safe).",
    )
    p.add_argument("--config", help="Path to .novel-factory.yaml / config.yaml")
    p.add_argument("--server", help="Novel Factory server base URL (e.g. http://host:8080)")
    p.add_argument("--book", help="Book ID on the Novel Factory server")
    p.add_argument("--staging-dir", help="Local staging directory for pulled chapters")
    p.add_argument(
        "--interface",
        help="Optional local network interface (e.g. en0) for VPN/TUN LAN bypass via curl",
    )

    sub = p.add_subparsers(dest="command", required=True)

    sp_q = sub.add_parser("queue", help="List finalized chapters waiting to be published")
    sp_q.set_defaults(func=cmd_queue)

    sp_pull = sub.add_parser("pull", help="Pull pure finalized chapters and verify SHA-256")
    sp_pull.add_argument(
        "--chapters",
        help="Optional chapter selector, e.g. '105' or '105-110,115' (default: all finalized)",
    )
    sp_pull.add_argument(
        "--allow-non-finalized",
        action="store_true",
        help="Allow pulling draft or published_frozen chapters as read-only copies",
    )
    sp_pull.set_defaults(func=cmd_pull)

    sp_sync = sub.add_parser(
        "sync-tomato",
        help="Safe DRAFT-ONLY prep for Tomato Writer (never clicks Publish)",
    )
    sp_sync.add_argument("--chapter", type=int, required=True, help="Chapter number to stage")
    sp_sync.add_argument("--file", help="Optional explicit path to chapter .md file")
    sp_sync.add_argument(
        "--copy-body",
        action="store_true",
        help="Copy clean chapter body text to macOS clipboard via pbcopy",
    )
    sp_sync.set_defaults(func=cmd_sync_tomato)

    sp_lock = sub.add_parser(
        "lock-published",
        help="Send SHA-256 receipt back to server to permanently freeze chapter",
    )
    sp_lock.add_argument("--chapter", type=int, required=True, help="Chapter number to lock")
    sp_lock.add_argument("--platform", help="Publishing platform name (default from config)")
    sp_lock.add_argument("--published-at", help="ISO-8601 publish timestamp (default: now UTC)")
    sp_lock.add_argument("--url", help="Optional public chapter URL on the platform")
    sp_lock.add_argument("--file", help="Optional explicit path to published chapter file")
    sp_lock.set_defaults(func=cmd_lock_published)

    return p


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        return int(args.func(args))
    except RuntimeError as exc:
        print(f"Error: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
