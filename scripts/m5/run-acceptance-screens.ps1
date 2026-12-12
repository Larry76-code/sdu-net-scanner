param(
  [string]$ServerRoot = "F:\sdu-ticket-system\.wt\server\integration",
  [string]$ClientRoot = "F:\sdu-ticket-system\.wt\scanner\integration",
  [int]$Port = 5099
)
$ErrorActionPreference = "Stop"
$py = "F:\SDU-Ticket-System\sdu-ticket-system\.venv\Scripts\python.exe"
$outDir = Join-Path $ClientRoot "evidence\step1\acceptance"
New-Item -ItemType Directory -Force -Path $outDir | Out-Null
$log = Join-Path $outDir "acceptance-run.log"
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
  Log "1/5 服务端准备（临时库 + 工单 + 签发配置）"
  & $py (Join-Path $ClientRoot "scripts\m1\m1_server_bootstrap.py") --server-root $ServerRoot --base-url $baseUrl --out $outDir 2>&1 | Tee-Object -FilePath $log -Append | Select-Object -Last 3
  if ($LASTEXITCODE -ne 0) { throw "bootstrap 失败" }
  Log "2/5 启动本地服务端（先清理端口占用）"
  Get-NetTCPConnection -LocalPort $Port -State Listen -ErrorAction SilentlyContinue | Select-Object -ExpandProperty OwningProcess -Unique | ForEach-Object { Stop-Process -Id $_ -Force -ErrorAction SilentlyContinue }
  Start-Sleep -Milliseconds 500
  $state = Join-Path $outDir "state.json"
  $serverProc = Start-Process -FilePath $py -ArgumentList @((Join-Path $ClientRoot "scripts\m1\m1_server_run.py"), "--server-root", $ServerRoot, "--state", $state, "--port", $Port) -PassThru -RedirectStandardOutput (Join-Path $outDir "server.log") -RedirectStandardError (Join-Path $outDir "server.err.log")
  $ready = $false
  for ($i = 0; $i -lt 60; $i++) { Start-Sleep -Milliseconds 500; try { $r = Invoke-WebRequest -Uri "$baseUrl/readyz" -UseBasicParsing -TimeoutSec 2; if ($r.StatusCode -eq 200) { $ready = $true; break } } catch { } }
  if (-not $ready) { throw "服务端未就绪" }
  Log "服务端就绪"
  Log "3/5 M2 E2E 上传真实 probe 报告（供 A12 展示）"
  Push-Location (Join-Path $ClientRoot "src-tauri")
  try {
    $env:M1_CONFIG = Join-Path $outDir "config-envelope.json"
    $env:M1_DATA_DIR = Join-Path $outDir "client-data"
    New-Item -ItemType Directory -Force -Path $env:M1_DATA_DIR | Out-Null
    & cargo test --test m2_e2e -- --nocapture 2>&1 | Tee-Object -FilePath (Join-Path $outDir "m2-e2e.log") | Select-Object -Last 12
    $e2eExit = $LASTEXITCODE
  } finally { Pop-Location }
  if ($e2eExit -ne 0) { Log "WARN: m2_e2e 失败，A12 截图将缺少 probe 报告（继续截 A21/A28）" } else { Log "m2_e2e 通过" }
  Log "4/5 Playwright 截图 A21/A28/A12"
  & $py (Join-Path $ClientRoot "scripts\m5\capture_acceptance.py") --state $state --base-url $baseUrl --out $outDir --ticket-id 1 2>&1 | Tee-Object -FilePath $log -Append | Select-Object -Last 5
  if ($LASTEXITCODE -ne 0) { throw "截图失败" }
  Log "5/5 验收截图完成"
  exit 0
} catch { Log ("验收截图失败: " + $_.Exception.Message); exit 1 } finally { if ($serverProc -and -not $serverProc.HasExited) { Stop-Process -Id $serverProc.Id -Force -ErrorAction SilentlyContinue } }