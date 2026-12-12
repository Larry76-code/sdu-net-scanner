<#
.SYNOPSIS
  A23 剪贴板诊断探针：在真实 Tauri App（WebView2）中检查 navigator.clipboard 可用性、
  权限状态与 readText() 是否挂起，并观测「从剪贴板导入」按钮点击后的 UI 反馈。

.DESCRIPTION
  独立于 run-ui-e2e.ps1 的根因诊断工具（A23 PARTIAL 时使用）。
  证据输出：evidence/step1/e2e/clipboard-diagnosis.log + clipboard-diagnosis.png。
#>
[CmdletBinding()]
param(
  [string]$AppExe = "",
  [string]$RepoRoot = "",
  [string]$OutDir = "",
  [int]$DriverPort = 4454,
  [int]$NativePort = 4455,
  [string]$NativeDriver = "F:\tools\webdriver\msedgedriver.exe"
)
$ErrorActionPreference = "Continue"
if ([string]::IsNullOrWhiteSpace($RepoRoot)) { $RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path }
if ([string]::IsNullOrWhiteSpace($AppExe)) { $AppExe = Join-Path $RepoRoot "src-tauri\target\debug\sdu-net-scanner.exe" }
if ([string]::IsNullOrWhiteSpace($OutDir)) { $OutDir = Join-Path $RepoRoot "evidence\step1\e2e" }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$DataDir = Join-Path $OutDir "client-data-diagnosis"
Remove-Item -Path $DataDir -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $DataDir | Out-Null
$log = Join-Path $OutDir "clipboard-diagnosis.log"
Set-Content -Path $log -Value "" -Encoding utf8
function Log([string]$m) {
  $line = "[{0}] {1}" -f (Get-Date -Format "HH:mm:ss"), $m
  Write-Host $line
  Add-Content -Path $log -Value $line -Encoding utf8
}
$script:Sid = ""
$script:WdBase = "http://127.0.0.1:$DriverPort"

function Invoke-WdRaw {
  param([string]$Method, [string]$Path, $Body = $null, [int]$TimeoutSec = 60)
  $params = @{ Method = $Method; Uri = ($script:WdBase + $Path); TimeoutSec = $TimeoutSec; SkipHttpErrorCheck = $true; UseBasicParsing = $true }
  if ($null -ne $Body) {
    $json = ConvertTo-Json -InputObject $Body -Depth 20 -Compress
    $params["ContentType"] = "application/json; charset=utf-8"
    $params["Body"] = [System.Text.Encoding]::UTF8.GetBytes($json)
  }
  try { $resp = Invoke-WebRequest @params } catch { return [pscustomobject]@{ Ok = $false; Status = 0; Value = $null; Error = $_.Exception.Message } }
  $parsed = $null
  try { $parsed = $resp.Content | ConvertFrom-Json } catch { }
  $value = $null
  if ($null -ne $parsed) { if ($parsed.PSObject.Properties.Name -contains "value") { $value = $parsed.value } }
  return [pscustomobject]@{ Ok = (($resp.StatusCode -ge 200) -and ($resp.StatusCode -lt 300)); Status = [int]$resp.StatusCode; Value = $value; Error = $resp.Content }
}
function Eval-Js {
  param([string]$Script, [object[]]$ArgList = @())
  $r = Invoke-WdRaw -Method POST -Path "/session/$script:Sid/execute/sync" -Body @{ script = $Script; args = $ArgList }
  if (-not $r.Ok) { throw ("execute/sync 失败: {0}" -f $r.Error) }
  return $r.Value
}
function Eval-JsAsync {
  param([string]$Script, [object[]]$ArgList = @(), [int]$TimeoutSec = 30)
  $r = Invoke-WdRaw -Method POST -Path "/session/$script:Sid/execute/async" -Body @{ script = $Script; args = $ArgList } -TimeoutSec $TimeoutSec
  if (-not $r.Ok) { throw ("execute/async 失败: {0}" -f $r.Error) }
  return $r.Value
}
function Wait-Port([int]$Port, [int]$TimeoutSec = 20) {
  $deadline = (Get-Date).AddSeconds($TimeoutSec)
  while ((Get-Date) -lt $deadline) {
    $c = $null
    try { $c = [System.Net.Sockets.TcpClient]::new(); if ($c.ConnectAsync("127.0.0.1", $Port).Wait(700) -and $c.Connected) { return $true } } catch { } finally { if ($null -ne $c) { $c.Dispose() } }
    Start-Sleep -Milliseconds 300
  }
  return $false
}
function Wait-BodyContains([string]$Needle, [int]$TimeoutSec = 20) {
  $deadline = (Get-Date).AddSeconds($TimeoutSec)
  while ((Get-Date) -lt $deadline) {
    try { $body = [string](Eval-Js -Script 'return document.body ? document.body.innerText : "";'); if ($body.Contains($Needle)) { return $body } } catch { }
    Start-Sleep -Milliseconds 400
  }
  return $null
}

# 清理 + 启动
foreach ($name in @("tauri-driver", "msedgedriver", "sdu-net-scanner")) {
  Get-Process -Name $name -ErrorAction SilentlyContinue | ForEach-Object { try { Stop-Process -Id $_.Id -Force -ErrorAction Stop } catch { } }
}
$env:NET_TOOL_DATA_DIR = $DataDir
$driverExe = (Get-Command tauri-driver -ErrorAction SilentlyContinue).Source
$proc = Start-Process -FilePath $driverExe -ArgumentList @("--port", "$DriverPort", "--native-port", "$NativePort", "--native-driver", $NativeDriver) -PassThru -WindowStyle Hidden -RedirectStandardOutput (Join-Path $OutDir "diagnosis-driver-out.log") -RedirectStandardError (Join-Path $OutDir "diagnosis-driver-err.log")
try {
  Log "启动 tauri-driver PID=$($proc.Id)"
  if (-not (Wait-Port -Port $DriverPort -TimeoutSec 30)) { throw "tauri-driver 未监听" }
  Start-Sleep -Milliseconds 2500
  $body = @{ capabilities = @{ alwaysMatch = @{ "tauri:options" = @{ application = $AppExe } } } }
  $r = Invoke-WdRaw -Method POST -Path "/session" -Body $body -TimeoutSec 120
  if (-not $r.Ok) { throw ("session 创建失败: {0}" -f $r.Error) }
  $script:Sid = [string]$r.Value.sessionId
  Log "session: $($script:Sid)"
  $null = Wait-BodyContains -Needle "从剪贴板导入" -TimeoutSec 40

  Log "== 1) 环境能力探测 =="
  $caps = Eval-Js -Script 'return { url: location.href, isSecureContext: window.isSecureContext, hasFocus: document.hasFocus(), clipboardType: typeof navigator.clipboard, readTextType: typeof (navigator.clipboard && navigator.clipboard.readText), writeTextType: typeof (navigator.clipboard && navigator.clipboard.writeText) };'
  Log ("caps: " + (ConvertTo-Json -InputObject $caps -Compress))

  Log "== 2) navigator.permissions clipboard-read 状态 =="
  $perm = Eval-JsAsync -Script 'const cb = arguments[arguments.length - 1]; if (!navigator.permissions) { cb({ unsupported: true }); return; } navigator.permissions.query({ name: "clipboard-read" }).then(function (p) { cb({ state: p.state }); }).catch(function (e) { cb({ error: String(e && e.name) + ": " + String(e && e.message) }); });' -TimeoutSec 20
  Log ("permission: " + (ConvertTo-Json -InputObject $perm -Compress))

  Log "== 3) 直接调用 navigator.clipboard.readText()（6s 超时竞速） =="
  Set-Clipboard -Value "E2E-DIAG-CLIPBOARD-TEXT" -ErrorAction Stop
  Log "已写入系统剪贴板: E2E-DIAG-CLIPBOARD-TEXT"
  $probe = Eval-JsAsync -Script ('const cb = arguments[arguments.length - 1];
const report = { phase: "start" };
let finished = false;
const timer = setTimeout(function () { if (!finished) { finished = true; report.result = "timeout"; cb(report); } }, 6000);
try {
  navigator.clipboard.readText().then(function (text) {
    if (finished) return; finished = true; clearTimeout(timer);
    report.result = "resolved"; report.text = text; report.length = text.length; cb(report);
  }).catch(function (error) {
    if (finished) return; finished = true; clearTimeout(timer);
    report.result = "rejected"; report.errorName = String(error && error.name); report.errorMessage = String(error && error.message); cb(report);
  });
} catch (error) {
  if (!finished) { finished = true; clearTimeout(timer); report.result = "threw"; report.error = String(error); cb(report); }
}') -TimeoutSec 30
  Log ("readText probe: " + (ConvertTo-Json -InputObject $probe -Compress))

  Log "== 4) App 内「从剪贴板导入」按钮点击反馈（真实路径） =="
  $before = [string](Eval-Js -Script 'return document.body ? document.body.innerText : "";')
  $click = Eval-Js -Script 'const el = document.querySelector("[data-action=\"import-clipboard\"]"); if (!el) return "missing"; el.click(); return "clicked";'
  Log ("点击结果: " + $click)
  Start-Sleep -Seconds 4
  $after = [string](Eval-Js -Script 'return document.body ? document.body.innerText : "";')
  $changed = ($before -ne $after)
  Log ("点击后 body 变化: " + $changed)
  if ($changed) {
    $diffLines = @(Compare-Object -ReferenceObject ($before -split "\n") -DifferenceObject ($after -split "\n") | Select-Object -First 8)
    Log ("body diff: " + (($diffLines | ForEach-Object { $_.InputObject }) -join " || "))
  } else {
    Log "body 完全无变化：按钮点击后 UI 无任何反馈（无 notice/error banner）"
  }
  $state = Eval-Js -Script 'const b = document.querySelector("[data-action=\"import-clipboard\"]"); return { disabled: b ? !!b.disabled : null, text: b ? b.textContent : null, errorBanners: Array.from(document.querySelectorAll(".banner")).map(function (n) { return n.textContent; }), notices: (document.querySelector(".banners") || {}).textContent || "" };'
  Log ("UI 状态: " + (ConvertTo-Json -InputObject $state -Compress))

  $shot = Invoke-WdRaw -Method GET -Path "/session/$script:Sid/screenshot"
  if ($shot.Ok) {
    [System.IO.File]::WriteAllBytes((Join-Path $OutDir "clipboard-diagnosis.png"), [Convert]::FromBase64String([string]$shot.Value))
    Log "截图: clipboard-diagnosis.png"
  }
} catch {
  Log ("诊断失败: " + $_.Exception.Message)
} finally {
  if (-not [string]::IsNullOrEmpty($script:Sid)) {
    $r = Invoke-WdRaw -Method DELETE -Path "/session/$script:Sid" -TimeoutSec 30
    Log ("DELETE /session status=" + $r.Status)
  }
  if ($null -ne $proc -and -not $proc.HasExited) { try { Stop-Process -Id $proc.Id -Force -ErrorAction Stop } catch { } }
  Start-Sleep -Seconds 2
  Get-Process -Name "sdu-net-scanner" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  Log "诊断结束"
}
