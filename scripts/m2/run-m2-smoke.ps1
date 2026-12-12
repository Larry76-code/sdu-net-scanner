<#
.SYNOPSIS
  T20/M2 端到端冒烟编排：服务端准备 -> 起本地服务端 -> 客户端 Rust m2_e2e（collect_full 真实采集 + 全量报告 + 上传）-> 校验入库。
.DESCRIPTION
  依赖：服务端 integration（M1..M4）、客户端 worktree（T16/T17 + m2_e2e）。
  证据输出：evidence/step1/m2/e2e/{m2-smoke.log,server.log,m2-e2e.log,verify.json}。
#>
param(
  [string]$ServerRoot = "F:\sdu-ticket-system\.wt\server\integration",
  [string]$ClientRoot = "F:\sdu-ticket-system\.wt\scanner\integration",
  [int]$Port = 5099
)
$ErrorActionPreference = "Stop"
$py = "F:\SDU-Ticket-System\sdu-ticket-system\.venv\Scripts\python.exe"
$outDir = Join-Path $ClientRoot "evidence\step1\m2\e2e"
New-Item -ItemType Directory -Force -Path $outDir | Out-Null
$log = Join-Path $outDir "m2-smoke.log"
$serverLog = Join-Path $outDir "server.log"
$e2eLog = Join-Path $outDir "m2-e2e.log"
function Log([string]$m) { $line = "[{0}] {1}" -f (Get-Date -Format "HH:mm:ss"), $m; Write-Host $line; Add-Content -Path $log -Value $line }
Set-Content -Path $log -Value ""
$env:PYTHONPATH = "F:/SDU-Ticket-System/step0/compat"
$tmp = Join-Path $ServerRoot ".test-artifacts\tmp"
New-Item -ItemType Directory -Force -Path $tmp | Out-Null
$env:TEMP = $tmp; $env:TMP = $tmp; $env:TMPDIR = $tmp
$env:NET_TOOL_TEST_KEYS_FILE = "F:\sdu-ticket-system\.test-secrets\test-keys.json"
$baseUrl = "http://127.0.0.1:$Port"
$serverProc = $null
try {
  Log "1/5 服务端准备（临时库 + 工单 + 签发离线配置）"
  & $py (Join-Path $ClientRoot "scripts\m1\m1_server_bootstrap.py") --server-root $ServerRoot --base-url $baseUrl --out $outDir 2>&1 | Tee-Object -FilePath $log -Append | Select-Object -Last 3
  if ($LASTEXITCODE -ne 0) { throw "bootstrap 失败" }
  Log "2/5 启动本地服务端 $baseUrl"
  $state = Join-Path $outDir "state.json"
  $serverProc = Start-Process -FilePath $py -ArgumentList @((Join-Path $ClientRoot "scripts\m1\m1_server_run.py"), "--server-root", $ServerRoot, "--state", $state, "--port", $Port) -PassThru -RedirectStandardOutput $serverLog -RedirectStandardError (Join-Path $outDir "server.err.log")
  $ready = $false
  for ($i = 0; $i -lt 60; $i++) {
    Start-Sleep -Milliseconds 500
    try { $resp = Invoke-WebRequest -Uri "$baseUrl/readyz" -UseBasicParsing -TimeoutSec 2; if ($resp.StatusCode -eq 200) { $ready = $true; break } } catch { }
  }
  if (-not $ready) { throw "服务端未就绪（见 server.log）" }
  Log "服务端就绪 /readyz=200"
  Log "3/5 客户端 Rust M2 E2E（collect_full 真实采集 + 全量报告 + 上传；约 60-90s）"
  Push-Location (Join-Path $ClientRoot "src-tauri")
  try {
    $env:M1_CONFIG = Join-Path $outDir "config-envelope.json"
    $env:M1_DATA_DIR = Join-Path $outDir "client-data"
    New-Item -ItemType Directory -Force -Path $env:M1_DATA_DIR | Out-Null
    & cargo test --test m2_e2e -- --nocapture 2>&1 | Tee-Object -FilePath $e2eLog | Select-Object -Last 40
    $e2eExit = $LASTEXITCODE
  } finally { Pop-Location }
  if ($e2eExit -ne 0) { throw "客户端 M2 E2E 失败（见 m2-e2e.log）" }
  Log "4/5 服务端校验 probe 报告入库"
  & $py (Join-Path $ClientRoot "scripts\m1\m1_server_verify.py") --server-root $ServerRoot --state $state 2>&1 | Tee-Object -FilePath (Join-Path $outDir "verify.json")
  $verifyExit = $LASTEXITCODE
  if ($verifyExit -ne 0) { throw "校验失败：未找到 probe 报告（见 verify.json）" }
  Log "5/5 M2 端到端冒烟通过"
  exit 0
} catch {
  Log ("M2 冒烟失败: " + $_.Exception.Message)
  exit 1
} finally {
  if ($serverProc -and -not $serverProc.HasExited) { Stop-Process -Id $serverProc.Id -Force -ErrorAction SilentlyContinue }
}