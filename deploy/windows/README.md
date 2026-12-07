# Novel Factory — Native Windows Single-Binary Deployment

Run Novel Factory directly on Windows (`x86_64`) as a **zero-dependency single binary** (`novel-factory.exe` with the React 19 workbench embedded inside) — no Docker Desktop or WSL2 networking required.

## 1. Download & Extract Release Bundle

Download `novel-factory-windows-x86_64.zip` and `SHA256SUMS.txt` from [GitHub Releases](https://github.com/YusenZhang0601/novel-factory/releases), verify the SHA-256 hash, and extract to `C:\novel-factory\`:

```powershell
# Verify integrity
(Get-FileHash -Algorithm SHA256 .\novel-factory-windows-x86_64.zip).Hash.ToLowerInvariant()

# Extract to C:\novel-factory
Expand-Archive -Path .\novel-factory-windows-x86_64.zip -DestinationPath C:\novel-factory -Force
```

## 2. Configure `.env` (Never Commit Secrets)

```powershell
cd C:\novel-factory
Copy-Item .env.example .env
# Edit .env and set OPENCODE_GO_API_KEY (or another provider key)
```

Restrict `.env` permissions to your user and `SYSTEM`:

```powershell
icacls C:\novel-factory\.env /inheritance:r /grant:r "${env:USERDOMAIN}\${env:USERNAME}:(F)" "SYSTEM:(F)"
```

## 3. Install as Persistent Windows Background Service

Run in an **Administrator PowerShell** prompt:

```powershell
powershell -ExecutionPolicy Bypass -File C:\novel-factory\deploy\windows\install-service.ps1
```

What `install-service.ps1` configures and verifies:
- Registers Scheduled Task `NovelFactory` with **`ExecutionTimeLimit = PT0S`** (disables Windows' default 72-hour task kill!) and automatic restart on failure.
- Explicitly reads back `(Get-ScheduledTask -TaskName NovelFactory).Settings.ExecutionTimeLimit` to verify `PT0S`.
- Creates Windows Firewall inbound rule `NovelFactory-TCP-8080` scoped to **Private / Domain** networks only (LAN access; never exposed on Public Wi-Fi profiles).
- Starts `novel-factory.exe`, seeds `C:\novel-factory\data\config\` non-destructively on first boot, and verifies `GET http://127.0.0.1:8080/api/v1/health`.

## 4. Operations & Uninstall

```powershell
# Check status & verify PT0S readback
(Get-ScheduledTask -TaskName NovelFactory).State
(Get-ScheduledTask -TaskName NovelFactory).Settings.ExecutionTimeLimit

# Tail logs
Get-Content -Wait -Tail 50 C:\novel-factory\logs\novel-factory.log

# Stop & remove task (preserves C:\novel-factory\data)
Stop-ScheduledTask -TaskName NovelFactory
Unregister-ScheduledTask -TaskName NovelFactory -Confirm:$false
Remove-NetFirewallRule -DisplayName "NovelFactory-TCP-8080" -ErrorAction SilentlyContinue
```
