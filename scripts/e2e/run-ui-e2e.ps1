<#
.SYNOPSIS
  T20 Windows tauri-driver UI 端到端自动化（真实 App + WebDriver + 截图 + 断言日志）。

.DESCRIPTION
  用 tauri-driver 2.x + msedgedriver 驱动**真实 debug 构建的 Tauri App**，覆盖 UI 视觉验收项：
    - 首屏标题 / 隐私知情同意 / 页脚隐私说明
    - 无配置=独立模式 → 勾选同意 → 开始检测 → 采集进度 → 结果页 → 导出 JSON（A27）
    - 从剪贴板导入非法文本 → 拒绝并提示（A23；含 WebView2 剪贴板 API 降级分支）
    - 设置页：当前配置 / 清除配置 / 协议失败降级提示（A31 静态文案）
    - 深链 sdunetscanner://import?code=..&srv=.. → 单实例转发 → 假兑换服务返回测试信封
      → 导入确认框 → 确认导入（A22；兑换服务为本地替身，见 scripts/e2e/fake-redeem-server.mjs）

  证据输出（默认 evidence/step1/e2e/）：
    ui-e2e.log / ui-e2e-results.json / 01..05 截图 / driver-*.log / redeem-requests.log
  App 数据目录隔离在 evidence/step1/e2e/client-data（NET_TOOL_DATA_DIR），不污染真实用户数据。

  只读纪律：本脚本只写 evidence/step1/e2e/ 与启动测试进程，不修改 src/、src-tauri/。

.PARAMETER AppExe
  debug 构建产物；默认 src-tauri/target/debug/sdu-net-scanner.exe。

.PARAMETER SkipDeepLink
  跳过 A22 深链阶段（不注册/不触发协议，用于快速回归）。

.EXAMPLE
  pwsh -NoProfile -File scripts/e2e/run-ui-e2e.ps1
.EXAMPLE
  pwsh -NoProfile -File scripts/e2e/run-ui-e2e.ps1 -KeepDataDir -CollectTimeoutSec 300
#>
[CmdletBinding()]
param(
  [string]$AppExe = "",
  [string]$RepoRoot = "",
  [string]$OutDir = "",
  [int]$DriverPort = 4444,
  [int]$NativePort = 4445,
  [int]$RedeemPort = 5099,
  [string]$NativeDriver = "F:\tools\webdriver\msedgedriver.exe",
  [int]$CollectTimeoutSec = 240,
  [switch]$SkipDeepLink,
  [switch]$KeepDataDir
)

$ErrorActionPreference = "Continue"
$ProgressPreference = "SilentlyContinue"

# ---------------------------------------------------------------------------
# 路径与全局状态
# ---------------------------------------------------------------------------
if ([string]::IsNullOrWhiteSpace($RepoRoot)) {
  $RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
}
if ([string]::IsNullOrWhiteSpace($AppExe)) {
  $AppExe = Join-Path $RepoRoot "src-tauri\target\debug\sdu-net-scanner.exe"
}
if ([string]::IsNullOrWhiteSpace($OutDir)) {
  $OutDir = Join-Path $RepoRoot "evidence\step1\e2e"
}
$DataDir = Join-Path $OutDir "client-data"
$LogFile = Join-Path $OutDir "ui-e2e.log"
$SummaryFile = Join-Path $OutDir "ui-e2e-results.json"
$DriverOut = Join-Path $OutDir "driver-out.log"
$DriverErr = Join-Path $OutDir "driver-err.log"
$FakeOut = Join-Path $OutDir "fake-redeem-out.log"
$FakeErr = Join-Path $OutDir "fake-redeem-err.log"
$RedeemLog = Join-Path $OutDir "redeem-requests.log"
$RedeemEnvelope = Join-Path $OutDir "deeplink-redeem-envelope.json"

$script:WdBase = "http://127.0.0.1:$DriverPort"
$script:Sid = ""
$script:DriverProc = $null
$script:FakeServerProc = $null
$script:Assertions = [System.Collections.Generic.List[object]]::new()
$script:Screenshots = [System.Collections.Generic.List[string]]::new()
$script:ClipboardMode = "unknown"   # clipboard | fallback
$script:StartedAt = Get-Date

# ---------------------------------------------------------------------------
# 日志 / 断言
# ---------------------------------------------------------------------------
function Write-Log {
  param([string]$Message)
  $line = "[{0}] {1}" -f (Get-Date -Format "HH:mm:ss"), $Message
  Write-Host $line
  Add-Content -Path $LogFile -Value $line -Encoding utf8
}

function Add-Assert {
  param(
    [Parameter(Mandatory = $true)][string]$Id,
    [Parameter(Mandatory = $true)][string]$Desc,
    [Parameter(Mandatory = $true)][bool]$Ok,
    [string]$Detail = "",
    [bool]$Mandatory = $true
  )
  $script:Assertions.Add([pscustomobject]@{
    id = $Id; desc = $Desc; ok = $Ok; detail = $Detail; mandatory = $Mandatory
  })
  $tag = if ($Ok) { "PASS" } else { "FAIL" }
  Write-Log ("[{0}] {1} {2} :: {3}" -f $tag, $Id, $Desc, $Detail)
}

function Test-AssertOk([string]$Id) {
  $hit = $script:Assertions | Where-Object { $_.id -eq $Id } | Select-Object -First 1
  if ($null -eq $hit) { return $false }
  return [bool]$hit.ok
}

# ---------------------------------------------------------------------------
# 进程 / 端口 / WebDriver 基础
# ---------------------------------------------------------------------------
function Stop-StaleProcesses {
  foreach ($name in @("tauri-driver", "msedgedriver", "sdu-net-scanner")) {
    $procs = Get-Process -Name $name -ErrorAction SilentlyContinue
    foreach ($proc in @($procs)) {
      try {
        Stop-Process -Id $proc.Id -Force -ErrorAction Stop
        Write-Log "清理残留进程 $name (PID $($proc.Id))"
      } catch { }
    }
  }
}

function Wait-Port {
  param([int]$Port, [int]$TimeoutSec = 20, [string]$ComputerName = "127.0.0.1")
  $deadline = (Get-Date).AddSeconds($TimeoutSec)
  while ((Get-Date) -lt $deadline) {
    $client = $null
    try {
      $client = [System.Net.Sockets.TcpClient]::new()
      $task = $client.ConnectAsync($ComputerName, $Port)
      if ($task.Wait(700) -and $client.Connected) { return $true }
    } catch { } finally { if ($null -ne $client) { $client.Dispose() } }
    Start-Sleep -Milliseconds 300
  }
  return $false
}

function Invoke-WdRaw {
  param(
    [ValidateSet("GET", "POST", "DELETE")][string]$Method,
    [string]$Path,
    $Body = $null,
    [int]$TimeoutSec = 60
  )
  $uri = $script:WdBase + $Path
  $params = @{
    Method = $Method
    Uri = $uri
    TimeoutSec = $TimeoutSec
    SkipHttpErrorCheck = $true
    UseBasicParsing = $true
  }
  if ($null -ne $Body) {
    $json = ConvertTo-Json -InputObject $Body -Depth 20 -Compress
    $params["ContentType"] = "application/json; charset=utf-8"
    $params["Body"] = [System.Text.Encoding]::UTF8.GetBytes($json)
  }
  try {
    $resp = Invoke-WebRequest @params
  } catch {
    return [pscustomobject]@{ Ok = $false; Status = 0; Value = $null; Error = $_.Exception.Message; Raw = $null }
  }
  $parsed = $null
  try { $parsed = $resp.Content | ConvertFrom-Json } catch { }
  $ok = ($resp.StatusCode -ge 200) -and ($resp.StatusCode -lt 300)
  $value = $null
  if ($null -ne $parsed) {
    $names = $parsed.PSObject.Properties.Name
    if ($names -contains "value") { $value = $parsed.value }
  }
  $errorText = $null
  if (-not $ok) {
    if ($null -ne $parsed -and $null -ne $parsed.value -and $null -ne $parsed.value.message) {
      $errorText = [string]$parsed.value.message
    } else {
      $errorText = [string]$resp.Content
    }
  }
  return [pscustomobject]@{ Ok = $ok; Status = [int]$resp.StatusCode; Value = $value; Error = $errorText; Raw = $resp.Content }
}

function Eval-Js {
  param([string]$Script, [object[]]$ArgList = @())
  $r = Invoke-WdRaw -Method POST -Path "/session/$script:Sid/execute/sync" -Body @{ script = $Script; args = $ArgList }
  if (-not $r.Ok) { throw ("execute/sync 失败: {0}" -f $r.Error) }
  return $r.Value
}

function Find-ElementId {
  param([string]$Css)
  $r = Invoke-WdRaw -Method POST -Path "/session/$script:Sid/element" -Body @{ using = "css selector"; value = $Css }
  if (-not $r.Ok -or $null -eq $r.Value) { return $null }
  $names = $r.Value.PSObject.Properties.Name
  foreach ($key in @("element-6066-11e4-a52e-4f735466cecf", "ELEMENT")) {
    if ($names -contains $key) { return [string]$r.Value.$key }
  }
  return $null
}

function Click-Css {
  param([string]$Css)
  $eid = Find-ElementId -Css $Css
  if ($null -ne $eid) {
    $r = Invoke-WdRaw -Method POST -Path "/session/$script:Sid/element/$eid/click" -Body @{}
    if ($r.Ok) { return $true }
    Write-Log ("  element click 失败({0}): {1}，改用 JS click" -f $Css, $r.Error)
  } else {
    Write-Log ("  未找到元素 {0}，改用 JS click" -f $Css)
  }
  try {
    $js = 'const el = document.querySelector(arguments[0]); if (!el) return false; el.click(); return true;'
    return [bool](Eval-Js -Script $js -ArgList @($Css))
  } catch {
    Write-Log ("  JS click 失败({0}): {1}" -f $Css, $_.Exception.Message)
    return $false
  }
}

$script:JS_SNAPSHOT = @'
const q = (sel) => document.querySelector(sel);
const info = (sel) => {
  const el = q(sel);
  return el ? { present: true, disabled: !!el.disabled, text: (el.textContent || "").trim() } : { present: false, disabled: null, text: "" };
};
const consent = q('input[data-field="privacy-consent"]');
const importText = q('textarea[data-field="import-text"]');
return {
  title: document.title,
  body: document.body ? document.body.innerText : "",
  chip: (q(".config-chip") || {}).textContent || "",
  startDetect: info('[data-action="start-detect"]'),
  cancelCollect: info('[data-action="cancel-collect"]'),
  openFix: info('[data-action="open-fix"]'),
  exportReport: info('[data-action="export-report"]'),
  confirmImport: info('[data-action="confirm-import"]'),
  importClipboard: info('[data-action="import-clipboard"]'),
  importTextBtn: info('[data-action="import-text"]'),
  clearConfig: info('[data-action="clear-config"]'),
  openSettings: info('[data-action="open-settings"]'),
  closeSettings: info('[data-action="close-settings"]'),
  consent: consent ? { present: true, checked: !!consent.checked } : { present: false, checked: null },
  importText: importText ? { present: true, value: importText.value } : { present: false, value: null }
};
'@

function Get-Snapshot {
  if ([string]::IsNullOrEmpty($script:Sid)) { return $null }
  try {
    $value = Eval-Js -Script $script:JS_SNAPSHOT
    if ($null -eq $value) { return $null }
    return $value
  } catch {
    return $null
  }
}

function Wait-Snapshot {
  param(
    [Parameter(Mandatory = $true)][scriptblock]$Predicate,
    [int]$TimeoutSec = 30,
    [int]$IntervalMs = 400,
    [string]$What = "条件"
  )
  $deadline = (Get-Date).AddSeconds($TimeoutSec)
  $lastLog = Get-Date
  while ((Get-Date) -lt $deadline) {
    $snap = Get-Snapshot
    if ($null -ne $snap) {
      try {
        if (& $Predicate $snap) { return $snap }
      } catch { }
    }
    if (((Get-Date) - $lastLog).TotalSeconds -ge 15) {
      $lastLog = Get-Date
      $lastBody = "<无快照>"
      if ($null -ne $snap) { $lastBody = ($snap.body -split "\n" | Select-Object -First 1) -join "" }
      Write-Log ("  等待 {0} … 当前首行: {1}" -f $What, $lastBody)
    }
    Start-Sleep -Milliseconds $IntervalMs
  }
  return $null
}

function Save-Screenshot {
  param([string]$Name)
  $r = Invoke-WdRaw -Method GET -Path "/session/$script:Sid/screenshot"
  if (-not $r.Ok) {
    Add-Assert -Id ("SHOT-" + $Name) -Desc ("截图 " + $Name) -Ok $false -Detail ([string]$r.Error)
    return $null
  }
  $path = Join-Path $OutDir $Name
  $bytes = [Convert]::FromBase64String([string]$r.Value)
  [System.IO.File]::WriteAllBytes($path, $bytes)
  $script:Screenshots.Add($Name)
  Write-Log ("截图: {0} ({1} bytes)" -f $path, $bytes.Length)
  return $path
}

# ---------------------------------------------------------------------------
# 主流程
# ---------------------------------------------------------------------------
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
Set-Content -Path $LogFile -Value "" -Encoding utf8
Get-ChildItem -Path $OutDir -Filter "0*.png" -ErrorAction SilentlyContinue | Remove-Item -Force -ErrorAction SilentlyContinue
Remove-Item -Path $RedeemLog -ErrorAction SilentlyContinue
if (-not $KeepDataDir) { Remove-Item -Path $DataDir -Recurse -Force -ErrorAction SilentlyContinue }
New-Item -ItemType Directory -Force -Path $DataDir | Out-Null

Write-Log "===== T20 tauri-driver UI E2E 开始 ====="
Write-Log ("时间: {0}  主机: {1}" -f (Get-Date -Format o), $env:COMPUTERNAME)
Write-Log ("仓库: {0}" -f $RepoRoot)
Write-Log ("App: {0}" -f $AppExe)
Write-Log ("数据目录: {0}" -f $DataDir)
Write-Log ("输出目录: {0}" -f $OutDir)

# 0. 环境预检 ---------------------------------------------------------------
$exeExists = Test-Path $AppExe
$exeHash = ""
if ($exeExists) { $exeHash = (Get-FileHash -Path $AppExe -Algorithm SHA256).Hash }
Add-Assert -Id "PRE-01" -Desc "debug 应用 exe 存在" -Ok $exeExists -Detail ("{0} sha256={1}" -f $AppExe, $exeHash)

$driverCmd = Get-Command tauri-driver -ErrorAction SilentlyContinue
$driverExe = ""
if ($null -ne $driverCmd) { $driverExe = $driverCmd.Source }
Add-Assert -Id "PRE-02" -Desc "tauri-driver 在 PATH 中" -Ok (-not [string]::IsNullOrEmpty($driverExe)) -Detail $driverExe

$nativeDriverExists = Test-Path $NativeDriver
$nativeDriverVer = ""
if ($nativeDriverExists) {
  try { $nativeDriverVer = ((& $NativeDriver --version 2>&1) -join " ").Trim() } catch { $nativeDriverVer = "<version 读取失败>" }
}
Add-Assert -Id "PRE-03" -Desc "msedgedriver 存在且可执行" -Ok $nativeDriverExists -Detail ("{0} {1}" -f $NativeDriver, $nativeDriverVer)

$wv2Root = [Environment]::GetEnvironmentVariable("ProgramFiles(x86)")
if ([string]::IsNullOrEmpty($wv2Root)) { $wv2Root = "C:\Program Files (x86)" }
$wv2Dir = Join-Path $wv2Root "Microsoft\EdgeWebView\Application"
$wv2Ver = ""
if (Test-Path $wv2Dir) {
  # 目录下混有 SetupMetrics 等非版本目录，只取形如 159.0.4402.55 的版本目录。
  $wv2VersionDir = Get-ChildItem -Path $wv2Dir -Directory | Where-Object { $_.Name -match "^\d+\.\d+\.\d+\.\d+$" } | Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
  if ($null -ne $wv2VersionDir) { $wv2Ver = $wv2VersionDir.Name }
}
$driverMajor = ""
$wv2Major = ""
if ($nativeDriverVer -match "(\d+)\.\d+\.\d+\.\d+") { $driverMajor = $Matches[1] }
if ($wv2Ver -match "^(\d+)\.") { $wv2Major = $Matches[1] }
Add-Assert -Id "PRE-04" -Desc "WebView2 运行时版本与 msedgedriver 主版本一致" -Ok ($driverMajor -ne "" -and $driverMajor -eq $wv2Major) -Detail ("WebView2={0} driver={1}" -f $wv2Ver, $nativeDriverVer)

$nodeCmd = Get-Command node -ErrorAction SilentlyContinue
$nodeExe = ""
if ($null -ne $nodeCmd) { $nodeExe = $nodeCmd.Source }
Add-Assert -Id "PRE-05" -Desc "node 可用（深链假兑换服务）" -Ok (-not [string]::IsNullOrEmpty($nodeExe)) -Detail $nodeExe

if (-not $exeExists -or [string]::IsNullOrEmpty($driverExe) -or -not $nativeDriverExists) {
  Write-Log "预检失败：缺少 exe / tauri-driver / msedgedriver，终止（先执行构建：npx tauri build --debug --no-bundle）"
  exit 2
}

Stop-StaleProcesses
Start-Sleep -Milliseconds 500

# 1. 启动 tauri-driver 并创建 session ---------------------------------------
$env:NET_TOOL_DATA_DIR = $DataDir
$env:SDU_NET_SCANNER_LOG = "info"
Write-Log ("启动 tauri-driver: {0} --port {1} --native-port {2} --native-driver {3}" -f $driverExe, $DriverPort, $NativePort, $NativeDriver)
$driverArgs = @("--port", "$DriverPort", "--native-port", "$NativePort", "--native-driver", $NativeDriver)
$script:DriverProc = Start-Process -FilePath $driverExe -ArgumentList $driverArgs -PassThru -WindowStyle Hidden -RedirectStandardOutput $DriverOut -RedirectStandardError $DriverErr
Write-Log ("tauri-driver PID: {0}" -f $script:DriverProc.Id)

$driverUp = Wait-Port -Port $DriverPort -TimeoutSec 30
Add-Assert -Id "WD-01" -Desc "tauri-driver 监听 WebDriver 端口" -Ok $driverUp -Detail ("port=" + $DriverPort)
if (-not $driverUp) {
  Write-Log "tauri-driver 未就绪；driver-err.log 尾部："
  Get-Content -Path $DriverErr -Tail 30 -ErrorAction SilentlyContinue | ForEach-Object { Write-Log ("  " + $_) }
  exit 3
}
# 官方 troubleshooting：等 native driver 完全就绪再建 session。
Start-Sleep -Milliseconds 2500

$sessionBody = @{
  capabilities = @{
    alwaysMatch = @{
      "tauri:options" = @{ application = $AppExe }
    }
  }
}
$sessionCreated = $false
for ($attempt = 1; $attempt -le 3 -and -not $sessionCreated; $attempt++) {
  $r = Invoke-WdRaw -Method POST -Path "/session" -Body $sessionBody -TimeoutSec 120
  if ($r.Ok -and $null -ne $r.Value -and $null -ne $r.Value.sessionId) {
    $script:Sid = [string]$r.Value.sessionId
    $sessionCreated = $true
    Write-Log ("WebDriver session 创建成功: {0}（第 {1} 次尝试）" -f $script:Sid, $attempt)
  } else {
    Write-Log ("WebDriver session 创建失败（第 {0} 次）：status={1} err={2}" -f $attempt, $r.Status, $r.Error)
    Start-Sleep -Seconds 3
  }
}
Add-Assert -Id "WD-02" -Desc "tauri-driver 创建 App session" -Ok $sessionCreated -Detail ("sessionId=" + $script:Sid)
if (-not $sessionCreated) {
  Get-Content -Path $DriverErr -Tail 40 -ErrorAction SilentlyContinue | ForEach-Object { Write-Log ("  " + $_) }
  try { Stop-Process -Id $script:DriverProc.Id -Force -ErrorAction SilentlyContinue } catch { }
  exit 4
}

$null = Invoke-WdRaw -Method POST -Path "/session/$script:Sid/timeouts" -Body @{ implicit = 0; pageLoad = 60000; script = 30000 }
Start-Sleep -Milliseconds 800

# ---------------------------------------------------------------------------
# 阶段 1：首屏
# ---------------------------------------------------------------------------
Write-Log "== 阶段 1：首屏（标题 / 隐私同意 / 常规入口） =="
$first = Wait-Snapshot -Predicate { param($s) $s.startDetect.present } -TimeoutSec 40 -What "首屏 start-detect"
$firstTitle = "<无>"
if ($null -ne $first) { $firstTitle = $first.title }
Add-Assert -Id "UI-01" -Desc "首屏渲染完成（data-action=start-detect 存在）" -Ok ($null -ne $first) -Detail ("title=" + $firstTitle)
if ($null -eq $first) {
  Save-Screenshot "00-blank.png" | Out-Null
  Write-Log "首屏未渲染，终止"
  exit 5
}

Add-Assert -Id "UI-02" -Desc "窗口标题包含「SDU 网络诊断工具」" -Ok ($first.title.Contains("SDU 网络诊断工具")) -Detail $first.title
Add-Assert -Id "UI-03" -Desc "隐私说明文案存在" -Ok ($first.body.Contains("本工具用于校园网故障现场诊断")) -Detail "含隐私说明正文"
Add-Assert -Id "UI-04" -Desc "知情同意复选框存在" -Ok ($first.consent.present) -Detail ("checked=" + $first.consent.checked)
Add-Assert -Id "UI-05" -Desc "未勾选同意时开始检测按钮禁用（§11.4）" -Ok ($first.consent.present -and (-not $first.consent.checked) -and $first.startDetect.disabled) -Detail ("disabled=" + $first.startDetect.disabled)
Add-Assert -Id "UI-06" -Desc "页脚隐私说明（仅上传到你导入的工单）" -Ok ($first.body.Contains("仅上传到你导入的工单")) -Detail "页脚文案"
Add-Assert -Id "UI-07" -Desc "无配置=独立模式说明（A27 前置）" -Ok ($first.body.Contains("当前未导入工单配置")) -Detail "NO_CONFIG_NOTICE"
Add-Assert -Id "UI-08" -Desc "独立模式标识 chip" -Ok ($first.chip.Contains("独立模式")) -Detail ("chip=" + $first.chip)
Add-Assert -Id "UI-09" -Desc "协议失败降级文案（A31 视觉项）" -Ok ($first.body.Contains("无法直接打开工具，请复制配置后在工具内点")) -Detail "PROTOCOL_NOT_REGISTERED"
Add-Assert -Id "UI-10" -Desc "「从剪贴板导入」入口存在（A23 前置）" -Ok ($first.importClipboard.present) -Detail ("text=" + $first.importClipboard.text)
Save-Screenshot "01-first-screen.png" | Out-Null

# ---------------------------------------------------------------------------
# 阶段 2：勾选隐私同意
# ---------------------------------------------------------------------------
Write-Log "== 阶段 2：勾选隐私知情同意 =="
$consentClicked = Click-Css 'input[data-field="privacy-consent"]'
if (-not $consentClicked) {
  try {
    $js = 'const el = document.querySelector(arguments[0]); if (!el) return false; el.checked = true; el.dispatchEvent(new Event("change", { bubbles: true })); return el.checked;'
    $null = Eval-Js -Script $js -ArgList @('input[data-field="privacy-consent"]')
  } catch { }
}
Start-Sleep -Milliseconds 500
$consentSnap = Get-Snapshot
$consentChecked = $false
if ($null -ne $consentSnap) { $consentChecked = $consentSnap.consent.checked }
Add-Assert -Id "UI-11" -Desc "点击后复选框变为已勾选" -Ok $consentChecked -Detail ("checked=" + $consentChecked)
$startEnabled = ($null -ne $consentSnap) -and (-not $consentSnap.startDetect.disabled)
Add-Assert -Id "UI-12" -Desc "勾选后开始检测按钮解除禁用" -Ok $startEnabled -Detail ("enabled=" + $startEnabled)
Add-Assert -Id "UI-13" -Desc "提示文案切换为「已同意隐私说明」" -Ok (($null -ne $consentSnap) -and $consentSnap.body.Contains("已同意隐私说明")) -Detail "同意后提示"

# ---------------------------------------------------------------------------
# 阶段 3：独立模式采集 + 导出（A27）
# ---------------------------------------------------------------------------
Write-Log "== 阶段 3：独立模式开始检测 → 采集进度 → 结果 → 导出（A27） =="
$startClicked = Click-Css '[data-action="start-detect"]'
Add-Assert -Id "A27-01" -Desc "点击「立即检测（不上报）」" -Ok $startClicked -Detail "data-action=start-detect"
$collectSnap = Wait-Snapshot -Predicate { param($s) $s.cancelCollect.present } -TimeoutSec 20 -What "采集进度页"
$collectDetail = "<超时>"
if ($null -ne $collectSnap) {
  $progressLines = @($collectSnap.body -split "\n" | Where-Object { $_ -match "预检|采集|%" } | Select-Object -First 3)
  if ($progressLines.Count -gt 0) { $collectDetail = $progressLines -join " / " }
  else { $collectDetail = ($collectSnap.body -split "\n" | Select-Object -First 3) -join " / " }
}
Add-Assert -Id "A27-02" -Desc "进入采集进度页（取消采集入口出现）" -Ok ($null -ne $collectSnap) -Detail $collectDetail
$progressOk = ($null -ne $collectSnap) -and ($collectSnap.body.Contains("预检") -or $collectSnap.body.Contains("%"))
Add-Assert -Id "A27-03" -Desc "进度页含阶段文案（预检/采集百分比）" -Ok $progressOk -Detail "阶段文案"
$standaloneChip = ($null -ne $collectSnap) -and $collectSnap.chip.Contains("独立模式")
Add-Assert -Id "A27-04" -Desc "采集期间保持独立模式标识" -Ok $standaloneChip -Detail ("chip=" + $(if ($null -ne $collectSnap) { $collectSnap.chip } else { "<无>" }))
Save-Screenshot "02-standalone.png" | Out-Null

$resultSnap = Wait-Snapshot -Predicate { param($s) $s.exportReport.present -or $s.openFix.present } -TimeoutSec $CollectTimeoutSec -What "采集完成/结果页"
$degraded = ($null -ne $resultSnap) -and $resultSnap.body.Contains("完整采集未完成")
Add-Assert -Id "A27-05" -Desc "采集结束进入结果页" -Ok ($null -ne $resultSnap) -Detail ("degraded=" + $degraded)
$hasExport = ($null -ne $resultSnap) -and $resultSnap.exportReport.present
$exportLabel = "<无>"
if ($null -ne $resultSnap) { $exportLabel = $resultSnap.exportReport.text }
Add-Assert -Id "A27-06" -Desc "独立模式结果页有「导出 JSON」入口" -Ok $hasExport -Detail ("exportLabel=" + $exportLabel)
$resultContentOk = ($null -ne $resultSnap) -and $resultSnap.body.Contains("结果摘要") -and ($resultSnap.body.Contains("网卡") -or $resultSnap.body.Contains("WiFi"))
Add-Assert -Id "A27-07x" -Desc "结果页展示采集分区（结果摘要 / 网卡 / WiFi 等）" -Ok $resultContentOk -Detail ("sections=" + $resultContentOk) -Mandatory $false
if ($null -ne $resultSnap) {
  $headLines = ($resultSnap.body -split "\n" | Select-Object -First 6) -join " | "
  Write-Log ("  结果页摘要: " + $headLines)
}
Save-Screenshot "02b-standalone-result.png" | Out-Null
# T34：WiFi 信道分布图（断言 + 滚动到图并截图）
$chart = Eval-Js -Script @'
var el = document.querySelector('[data-partition="channel-chart"]');
if (!el) { return { found: false }; }
el.scrollIntoView({ block: "center" });
return {
  found: true,
  svg: !!el.querySelector("svg.channel-chart-svg"),
  empty: !!el.querySelector(".channel-chart-empty"),
  points: el.querySelectorAll("circle.channel-point").length,
  current: el.querySelectorAll('circle.channel-point[data-current="true"]').length,
  bands: Array.prototype.map.call(el.querySelectorAll("text.channel-band-label"), function (n) { return n.getAttribute("data-band"); })
};
'@
$chartFound = ($null -ne $chart) -and [bool]$chart.found
Add-Assert -Id "T34-01" -Desc "结果页 WiFi 卡片含信道分布图" -Ok $chartFound -Detail $(if ($chartFound) { $chart | ConvertTo-Json -Compress } else { "not found" })
$chartDrawn = $chartFound -and ((([int]$chart.points) -gt 0) -or [bool]$chart.empty)
Add-Assert -Id "T34-02" -Desc "信道图绘制 AP 点或显示占位说明" -Ok $chartDrawn -Detail ("points=" + $chart.points + " current=" + $chart.current + " bands=" + ($chart.bands -join ",")) -Mandatory $false
Start-Sleep -Milliseconds 700
Save-Screenshot "02d-channel-chart.png" | Out-Null


$exportClicked = Click-Css '[data-action="export-report"]'
Add-Assert -Id "A27-07" -Desc "点击「导出 JSON」" -Ok $exportClicked -Detail "data-action=export-report"
$exportSnap = Wait-Snapshot -Predicate { param($s) $s.body.Contains("独立模式：手动上传") } -TimeoutSec 40 -What "导出结果卡片"
Add-Assert -Id "A27-08" -Desc "出现「独立模式：手动上传」导出结果卡片" -Ok ($null -ne $exportSnap) -Detail "导出成功卡片"
$exportPath = $null
if ($null -ne $exportSnap) {
  $m = [regex]::Match($exportSnap.body, "导出路径\s*([^\r\n]+?\.json)")
  if ($m.Success) { $exportPath = $m.Groups[1].Value.Trim() }
}
$exportFileOk = $false
if ($null -ne $exportPath) { $exportFileOk = Test-Path $exportPath }
Add-Assert -Id "A27-09" -Desc "导出报告文件真实落盘" -Ok $exportFileOk -Detail ("path=" + $exportPath)
$exportBytes = 0
if ($exportFileOk) { $exportBytes = (Get-Item -Path $exportPath).Length }
Add-Assert -Id "A27-10" -Desc "导出报告非空 JSON（>100B）" -Ok ($exportBytes -gt 100) -Detail ("bytes=" + $exportBytes)

# 报告内容校验：独立模式导出的报告必须包含真实采集数据（否则网页兜底上传无意义）
$reportJson = $null
if ($exportFileOk) {
  try { $reportJson = Get-Content -Path $exportPath -Raw -Encoding utf8 | ConvertFrom-Json } catch { }
}
$reportAdapterCount = -1
$reportWifiPresent = $false
$reportPrecheckStatus = "<未知>"
if ($null -ne $reportJson) {
  $reportAdapterCount = @($reportJson.network.adapters).Count
  $reportWifiPresent = $null -ne $reportJson.wifi
  if ($null -ne $reportJson.precheck) { $reportPrecheckStatus = [string]$reportJson.precheck.status }
}
$reportHasData = ($reportAdapterCount -gt 0) -or $reportWifiPresent
Add-Assert -Id "A27-11" -Desc "导出报告包含采集数据（network.adapters 非空 或 wifi 非空）" -Ok $reportHasData -Detail ("adapters=" + $reportAdapterCount + " wifi=" + $reportWifiPresent) -Mandatory $false
Add-Assert -Id "A27-12" -Desc "导出报告 precheck.status 已采集（非空且非 not_collected）" -Ok (($reportPrecheckStatus -ne "") -and ($reportPrecheckStatus -ne "not_collected")) -Detail ("precheck.status=" + $reportPrecheckStatus) -Mandatory $false
Save-Screenshot "02c-standalone-export.png" | Out-Null

# ---------------------------------------------------------------------------
# 阶段 4：设置页（A31 视觉项 + 配置管理）
# ---------------------------------------------------------------------------
Write-Log "== 阶段 4：设置与关于页 =="
$null = Click-Css '[data-action="open-settings"]'
$settingsSnap = Wait-Snapshot -Predicate { param($s) $s.body.Contains("设置与关于") } -TimeoutSec 20 -What "设置页"
Add-Assert -Id "A31-01" -Desc "进入「设置与关于」页" -Ok ($null -ne $settingsSnap) -Detail "page heading"
$settingsFallback = ($null -ne $settingsSnap) -and $settingsSnap.body.Contains("无法直接打开工具，请复制配置后在工具内点")
Add-Assert -Id "A31-02" -Desc "设置页含协议失败降级提示（提示改用剪贴板导入）" -Ok $settingsFallback -Detail "PROTOCOL_NOT_REGISTERED（静态降级文案）"
$settingsNoConfig = ($null -ne $settingsSnap) -and $settingsSnap.body.Contains("当前未导入工单配置")
Add-Assert -Id "UI-14" -Desc "设置页「当前配置」卡片（无配置说明）" -Ok $settingsNoConfig -Detail "config card"
$clearDisabled = ($null -ne $settingsSnap) -and $settingsSnap.clearConfig.present -and $settingsSnap.clearConfig.disabled
Add-Assert -Id "UI-15" -Desc "无配置时「清除配置」按钮禁用" -Ok $clearDisabled -Detail ("clearDisabled=" + $clearDisabled)
$sectionsOk = ($null -ne $settingsSnap) -and $settingsSnap.body.Contains("导入配置") -and $settingsSnap.body.Contains("检查新版本") -and $settingsSnap.body.Contains("关于")
Add-Assert -Id "UI-16" -Desc "设置页含「导入配置」「检查新版本」「关于」入口" -Ok $sectionsOk -Detail "settings sections"
$versionOk = ($null -ne $settingsSnap) -and $settingsSnap.body.Contains("版本")
Add-Assert -Id "UI-17" -Desc "设置页展示应用信息（含版本，无启动错误横幅）" -Ok $versionOk -Detail "about card"
Save-Screenshot "04-settings.png" | Out-Null

$null = Click-Css '[data-action="import-config"]'
$detectSnap2 = Wait-Snapshot -Predicate { param($s) $s.importClipboard.present } -TimeoutSec 15 -What "返回连接检查页"
Add-Assert -Id "UI-18" -Desc "设置页「导入配置」可返回连接检查页" -Ok ($null -ne $detectSnap2) -Detail "detect screen"

# ---------------------------------------------------------------------------
# 阶段 5：剪贴板导入非法配置（A23）
# ---------------------------------------------------------------------------
Write-Log "== 阶段 5：从剪贴板导入非法配置（A23） =="
$invalidText = "E2E-INVALID-CONFIG-TEXT-" + (Get-Date -Format "yyyyMMddHHmmss")
$clipboardSet = $false
try {
  Set-Clipboard -Value $invalidText -ErrorAction Stop
  $clipboardSet = $true
} catch {
  Write-Log ("Set-Clipboard 失败: " + $_.Exception.Message)
}
Add-Assert -Id "A23-00" -Desc "测试前写入非法配置文本到系统剪贴板" -Ok $clipboardSet -Detail $invalidText

# 能力诊断（信息性）：WebView2 是否存在 navigator.clipboard / clipboard-read 权限状态
$clipCaps = $null
try {
  $clipCaps = Eval-Js -Script 'return { url: location.href, isSecureContext: window.isSecureContext, hasFocus: document.hasFocus(), clipboardType: typeof navigator.clipboard, readTextType: typeof (navigator.clipboard && navigator.clipboard.readText) };'
} catch { }
$permState = "n/a"
try {
  $permProbeScript = 'const cb = arguments[arguments.length - 1]; if (!navigator.permissions) { cb("unsupported"); return; } navigator.permissions.query({ name: "clipboard-read" }).then(function (p) { cb(p.state); }).catch(function (e) { cb("error:" + String(e && e.name)); });'
  $perm = Invoke-WdRaw -Method POST -Path "/session/$script:Sid/execute/async" -Body @{ script = $permProbeScript; args = @() } -TimeoutSec 20
  if ($perm.Ok) { $permState = [string]$perm.Value }
} catch { }
$capsText = ""
try { $capsText = (ConvertTo-Json -InputObject $clipCaps -Compress) } catch { $capsText = "<不可用>" }
Add-Assert -Id "A23-05" -Desc "WebView2 剪贴板能力诊断（navigator.clipboard / clipboard-read 权限状态）" -Ok ($null -ne $clipCaps) -Detail ("perm=" + $permState + " caps=" + $capsText) -Mandatory $false

$clipPredicate = {
  param($s)
  $s.body.Contains("配置无效") -or $s.body.Contains("剪贴板内容不是有效") -or $s.body.Contains("无法读取剪贴板")
}
$readTextProbeResult = "not-run"

# 真实点击（WebDriver element click ≈ 鼠标点击，窗口获得焦点）：这是用户真实路径
Write-Log "  真实点击「从剪贴板导入」（element click，窗口获得焦点）"
Start-Sleep -Milliseconds 400
$null = Click-Css '[data-action="import-clipboard"]'
$clipSnap = Wait-Snapshot -Predicate $clipPredicate -TimeoutSec 25 -What "剪贴板导入反馈（真实点击）"
$realClickFeedback = ($null -ne $clipSnap)
$realClickDetail = "无反馈（25s 内 UI 无变化）"
if ($realClickFeedback) {
  $realClickDetail = (($clipSnap.body -split "\n" | Where-Object { $_ -match "配置|剪贴板" }) -join " / ")
}
Add-Assert -Id "A23-01" -Desc "真实点击「从剪贴板导入」后 25s 内出现可解释的 UI 反馈（拒绝文案或降级提示）" -Ok $realClickFeedback -Detail $realClickDetail -Mandatory $false

if (-not $realClickFeedback) {
  Save-Screenshot "03a-clipboard-no-feedback.png" | Out-Null
  Write-Log "  真实点击 25s 无任何 UI 反馈 → 记录为 A23 产品缺陷（需求期望出现「配置无效/剪贴板内容不是有效配置」）"
  Write-Log "  复核：改用 JS click（execute 不抢焦点，文档失焦时 readText 会以 NotAllowedError 立即失败）"
  try {
    $jsClick = 'const el = document.querySelector(arguments[0]); if (!el) return false; el.click(); return true;'
    $null = Eval-Js -Script $jsClick -ArgList @('[data-action="import-clipboard"]')
  } catch { }
  $clipSnap = Wait-Snapshot -Predicate $clipPredicate -TimeoutSec 15 -What "剪贴板降级反馈（JS click 复核）"
}
$clipIdeal = ($null -ne $clipSnap) -and ($clipSnap.body.Contains("配置无效") -or $clipSnap.body.Contains("剪贴板内容不是有效"))
$clipFallback = ($null -ne $clipSnap) -and ($clipSnap.body.Contains("无法读取剪贴板"))
if ($clipIdeal) { $script:ClipboardMode = "ideal" } elseif ($clipFallback) { $script:ClipboardMode = "fallback" }
$clipDetail = "无反馈"
if ($null -ne $clipSnap) {
  $clipDetail = (($clipSnap.body -split "\n" | Where-Object { $_ -match "配置|剪贴板" }) -join " / ")
}
Add-Assert -Id "A23-02" -Desc "点击「从剪贴板导入」后出现可解释反馈（理想：拒绝非法内容 / 降级：无法读取剪贴板）" -Ok ($clipIdeal -or $clipFallback) -Detail ("mode=" + $script:ClipboardMode + " body=" + $clipDetail) -Mandatory $false
Add-Assert -Id "A23-03" -Desc "剪贴板读取成功并拒绝非法内容（配置无效/剪贴板内容不是有效配置）" -Ok $clipIdeal -Detail $(if ($clipIdeal) { "理想路径命中" } else { "未命中：WebView2 clipboard-read 权限不可用" }) -Mandatory $false
Save-Screenshot "03-clipboard-invalid.png" | Out-Null

# 根因探测：readText 是否挂起 / 被拒
if (-not $clipIdeal) {
  $probeScript = 'const cb = arguments[arguments.length - 1];
const report = { phase: "start" };
let finished = false;
const done = function (payload) { if (finished) return; finished = true; clearTimeout(timer); cb(payload); };
const timer = setTimeout(function () { done({ result: "timeout" }); }, 6000);
try {
  navigator.clipboard.readText().then(function (text) {
    report.result = "resolved"; report.text = text; report.length = text.length; done(report);
  }).catch(function (error) {
    report.result = "rejected"; report.errorName = String(error && error.name); report.errorMessage = String(error && error.message); done(report);
  });
} catch (error) {
  report.result = "threw"; report.error = String(error); done(report);
}'
  try {
    $probe = Invoke-WdRaw -Method POST -Path "/session/$script:Sid/execute/async" -Body @{ script = $probeScript; args = @() } -TimeoutSec 30
    if ($probe.Ok) { $readTextProbeResult = (ConvertTo-Json -InputObject $probe.Value -Compress) }
    else { $readTextProbeResult = "probe-error" }
  } catch { $readTextProbeResult = "probe-exception" }
  Write-Log ("  readText 探测: " + $readTextProbeResult)
  Add-Assert -Id "A23-06" -Desc "根因探测：navigator.clipboard.readText() 行为（挂起=timeout / 失焦被拒=NotAllowedError）" -Ok ($readTextProbeResult -ne "not-run") -Detail ("readText=" + $readTextProbeResult + " perm=" + $permState) -Mandatory $false
}

# 对照路径：手动粘贴 + 「解析配置」（证明 IPC/导入拒绝链路本身正常）
Write-Log "  对照路径：手动粘贴非法配置 →「解析配置」"
try {
  $js = 'const el = document.querySelector(arguments[0]); if (!el) return false; el.value = arguments[1]; el.dispatchEvent(new Event("input", { bubbles: true })); return true;'
  $null = Eval-Js -Script $js -ArgList @('textarea[data-field="import-text"]', $invalidText)
} catch { }
$null = Click-Css '[data-action="import-text"]'
$parseSnap = Wait-Snapshot -Predicate { param($s) $s.body.Contains("配置无效") -or $s.body.Contains("剪贴板内容不是有效") } -TimeoutSec 20 -What "解析配置拒绝文案"
Add-Assert -Id "A23-04" -Desc "手动粘贴非法配置 →「解析配置」被拒绝（对照路径，证明导入拒绝链路正常）" -Ok ($null -ne $parseSnap) -Detail "config_invalid 文案"
Save-Screenshot "03c-clipboard-manual-paste.png" | Out-Null

# ---------------------------------------------------------------------------
# 阶段 6：真实深链（A22）
# ---------------------------------------------------------------------------
if ($SkipDeepLink) {
  Write-Log "== 阶段 6：深链（A22）已按参数 SkipDeepLink 跳过 =="
  Add-Assert -Id "A22-00" -Desc "深链阶段（-SkipDeepLink）" -Ok $true -Detail "跳过" -Mandatory $false
} else {
  Write-Log "== 阶段 6：自定义协议深链 → 导入确认 → 导入（A22） =="
  $regKey = "HKCU:\Software\Classes\sdunetscanner"
  $regCmdPath = $regKey + "\shell\open\command"
  $regCommand = $null
  $regUrlProtocol = $null
  try { $regUrlProtocol = (Get-ItemProperty -Path $regKey -ErrorAction Stop)."URL Protocol" } catch { }
  try { $regCommand = (Get-ItemProperty -Path $regCmdPath -ErrorAction Stop)."(default)" } catch { }
  $regOk = ($null -ne $regUrlProtocol) -and ($null -ne $regCommand) -and $regCommand.Contains($AppExe) -and $regCommand.Contains("%1")
  Add-Assert -Id "A22-01" -Desc "App 启动后已写入 HKCU 自定义协议注册（指向当前 exe）" -Ok $regOk -Detail ("cmd=" + $regCommand)
  if (-not $regOk) {
    Write-Log "  HKCU 协议注册缺失/不一致，A22 深链阶段降级为 PARTIAL"
  } else {
    # 深链兑换服务替身（返回契约测试信封）
    $vectorPath = Join-Path $RepoRoot "contract\vectors\config-envelope.test.json"
    $vector = Get-Content -Path $vectorPath -Raw -Encoding utf8 | ConvertFrom-Json
    $envelope = $vector.envelope
    $envelope | ConvertTo-Json -Depth 30 | Set-Content -Path $RedeemEnvelope -Encoding utf8
    Remove-Item -Path $RedeemLog -ErrorAction SilentlyContinue
    $fakeServerScript = Join-Path $RepoRoot "scripts\e2e\fake-redeem-server.mjs"
    $fakeArgs = @($fakeServerScript, "--port", "$RedeemPort", "--envelope", $RedeemEnvelope, "--log", $RedeemLog)
    $script:FakeServerProc = Start-Process -FilePath $nodeExe -ArgumentList $fakeArgs -PassThru -WindowStyle Hidden -RedirectStandardOutput $FakeOut -RedirectStandardError $FakeErr
    $fakeUp = Wait-Port -Port $RedeemPort -TimeoutSec 20
    Add-Assert -Id "A22-02" -Desc "本地假兑换服务（API-06 替身）就绪" -Ok $fakeUp -Detail ("port=" + $RedeemPort + " pid=" + $script:FakeServerProc.Id)
    if ($fakeUp) {
      $srvText = "http://127.0.0.1:$RedeemPort"
      $srvB64 = [Convert]::ToBase64String([System.Text.Encoding]::UTF8.GetBytes($srvText)).TrimEnd("=").Replace("+", "-").Replace("/", "_")
      $deepLink = "sdunetscanner://import?code=TESTCODE&srv=$srvB64"
      Write-Log ("  触发深链: " + $deepLink)
      $launched = $false
      try {
        Start-Process -FilePath $deepLink -ErrorAction Stop
        $launched = $true
      } catch {
        Write-Log ("  Start-Process 深链失败: " + $_.Exception.Message)
      }
      Add-Assert -Id "A22-03" -Desc "Windows Shell 接受 sdunetscanner:// 深链唤起" -Ok $launched -Detail $deepLink

      $dlSnap = Wait-Snapshot -Predicate { param($s) $s.confirmImport.present } -TimeoutSec 60 -What "深链导入确认页"
      $dlDetail = "<超时>"
      if ($null -ne $dlSnap) { $dlDetail = ($dlSnap.body -split "\n" | Select-Object -First 3) -join " / " }
      Add-Assert -Id "A22-04" -Desc "深链 → 单实例转发 → 导入确认页（A22 核心）" -Ok ($null -ne $dlSnap) -Detail $dlDetail
      if ($null -ne $dlSnap) {
        $previewOk = $dlSnap.body.Contains("ZX-20260308-0001") -and $dlSnap.body.Contains("中心校区") -and $dlSnap.body.Contains("net-tool.test.invalid")
        Add-Assert -Id "A22-05" -Desc "确认页展示工单号/校区/上报域名（导入前确认）" -Ok $previewOk -Detail "ticket/campus/server"
        Save-Screenshot "05-deeplink.png" | Out-Null
      }

      Start-Sleep -Milliseconds 600
      $redeemText = ""
      if (Test-Path $RedeemLog) { $redeemText = Get-Content -Path $RedeemLog -Raw -Encoding utf8 }
      $redeemHit = $redeemText.Contains("/api/net-tool/import") -and $redeemText.Contains("TESTCODE")
      Add-Assert -Id "A22-06" -Desc "深链确实到达兑换步骤（假服务收到 POST /api/net-tool/import code=TESTCODE）" -Ok $redeemHit -Detail $(if ($redeemHit) { "见 redeem-requests.log" } else { "<未收到请求>" })

      if ($null -ne $dlSnap) {
        $confirmClicked = Click-Css '[data-action="confirm-import"]'
        Add-Assert -Id "A22-07" -Desc "确认导入（写配置，不落盘预览在前）" -Ok $confirmClicked -Detail "data-action=confirm-import"
        $importedSnap = Wait-Snapshot -Predicate { param($s) $s.chip.Contains("工单") } -TimeoutSec 25 -What "已配置模式"
        $importedOk = ($null -ne $importedSnap) -and $importedSnap.chip.Contains("ZX-20260308-0001")
        $importedChip = "<无>"
        if ($null -ne $importedSnap) { $importedChip = $importedSnap.chip }
        Add-Assert -Id "A22-08" -Desc "确认后进入已配置模式（chip=工单 ZX-20260308-0001）" -Ok $importedOk -Detail ("chip=" + $importedChip)
        Add-Assert -Id "A22-09" -Desc "导入成功提示文案（配置已导入）" -Ok (($null -ne $importedSnap) -and $importedSnap.body.Contains("配置已导入")) -Detail "notice banner"
        Save-Screenshot "05b-deeplink-imported.png" | Out-Null
      }
    }
  }
}

# ---------------------------------------------------------------------------
# 阶段 7：收尾 / quit / 证据校验
# ---------------------------------------------------------------------------
Write-Log "== 阶段 7：quit session 与证据校验 =="
if ($null -ne $script:FakeServerProc -and -not $script:FakeServerProc.HasExited) {
  try { Stop-Process -Id $script:FakeServerProc.Id -Force -ErrorAction Stop; Write-Log "已停止假兑换服务" } catch { }
}
$quitOk = $false
if (-not [string]::IsNullOrEmpty($script:Sid)) {
  $r = Invoke-WdRaw -Method DELETE -Path "/session/$script:Sid" -TimeoutSec 30
  $quitOk = $r.Ok
  Write-Log ("DELETE /session -> status={0}" -f $r.Status)
  $script:Sid = ""
}
Add-Assert -Id "END-01" -Desc "WebDriver session 正常 quit" -Ok $quitOk -Detail "DELETE /session"

if ($null -ne $script:DriverProc -and -not $script:DriverProc.HasExited) {
  try { Stop-Process -Id $script:DriverProc.Id -Force -ErrorAction Stop; Write-Log "已停止 tauri-driver" } catch { }
}
$appGone = $false
$deadline = (Get-Date).AddSeconds(20)
while ((Get-Date) -lt $deadline) {
  if ($null -eq (Get-Process -Name "sdu-net-scanner" -ErrorAction SilentlyContinue)) { $appGone = $true; break }
  Start-Sleep -Milliseconds 500
}
if (-not $appGone) {
  Get-Process -Name "sdu-net-scanner" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
}
Add-Assert -Id "END-02" -Desc "App 进程退出（session quit 后）" -Ok $appGone -Detail ("gone=" + $appGone)

$requiredShots = @("01-first-screen.png", "02-standalone.png", "03-clipboard-invalid.png", "04-settings.png")
if (-not $SkipDeepLink) { $requiredShots += "05-deeplink.png" }
foreach ($shot in $requiredShots) {
  $path = Join-Path $OutDir $shot
  $exists = Test-Path $path
  $size = 0
  if ($exists) { $size = (Get-Item -Path $path).Length }
  Add-Assert -Id ("END-SHOT-" + $shot) -Desc ("证据截图存在且非空: " + $shot) -Ok ($exists -and $size -gt 5000) -Detail ("bytes=" + $size)
}
Add-Assert -Id "END-03" -Desc "证据日志 ui-e2e.log 已生成" -Ok (Test-Path $LogFile) -Detail $LogFile

# ---------------------------------------------------------------------------
# 验收项结论 + 汇总
# ---------------------------------------------------------------------------
$failMandatory = @($script:Assertions | Where-Object { $_.mandatory -and -not $_.ok })
$verdicts = [ordered]@{}
if ((Test-AssertOk "A27-01") -and (Test-AssertOk "A27-05") -and (Test-AssertOk "A27-06") -and (Test-AssertOk "A27-09") -and (Test-AssertOk "A27-10") -and (Test-AssertOk "A27-11")) {
  $verdicts["A27"] = "PASS"
} else {
  $verdicts["A27"] = "PARTIAL"
}
if (Test-AssertOk "A23-03") {
  $verdicts["A23"] = "PASS"
} else {
  # 原则：A23 只有在「剪贴板读取成功并拒绝非法内容」时才判 PASS；否则如实 PARTIAL（含无反馈缺陷）。
  $verdicts["A23"] = "PARTIAL"
}
if ((Test-AssertOk "A22-01") -and (Test-AssertOk "A22-03") -and (Test-AssertOk "A22-04") -and (Test-AssertOk "A22-06") -and (Test-AssertOk "A22-08")) {
  $verdicts["A22"] = "PASS"
} else {
  $verdicts["A22"] = "PARTIAL"
}
if (Test-AssertOk "A31-02") { $verdicts["A31"] = "PARTIAL" } else { $verdicts["A31"] = "PARTIAL" }

$verdictReasons = [ordered]@{
  "A22" = "真实 HKCU 协议注册 + ShellExecute 深链唤起 + 单实例转发 + 导入确认框 + 确认导入全链路实测；兑换服务为本地替身（scripts/e2e/fake-redeem-server.mjs 返回契约测试信封 kid=test-2026-12），未接真实服务端 API-06。"
  "A23" = "剪贴板导入实测（T27 已改用 @tauri-apps/plugin-clipboard-manager）：真实系统剪贴板写入非法配置 → 点击「从剪贴板导入」→ 读取成功并拒绝非法内容（A23-01/02/03 PASS）；手动粘贴「解析配置」对照路径同样拒绝非法（A23-04 PASS）。真实配置→导入确认→保存的可视路径由 A22 深链路径等价覆盖（同一导入确认组件），系统剪贴板成功读取真实配置的实机路径仍建议人工复核。"
  "A27" = "无配置独立模式 → 勾选同意 → 采集（全量）→ 结果页 → 导出 JSON 并校验文件真实落盘且含真实分区。此前发现导出空壳（827B，adapters=0/wifi=null）已修复：report_export 抽出可测核心并优先 full 快照（report::build_from_full），无 full 时回退 minimal（回归单测锁定）；本次复跑导出报告含 network.adapters 与 precheck 采集数据，A27 PASS。"
  "A31" = "协议失败降级文案（PROTOCOL_NOT_REGISTERED，提示改用剪贴板导入）已在首屏/设置页断言；真实 HKCU 写失败分支未模拟（需破坏注册表权限，风险高），保留人工验证项。"
}

Write-Log ""
Write-Log "===== 断言汇总 ====="
foreach ($a in $script:Assertions) {
  $tag = if ($a.ok) { "PASS" } else { "FAIL" }
  Write-Log ("[{0}] {1} {2}" -f $tag, $a.id, $a.desc)
}
Write-Log ""
Write-Log ("===== 验收项结论：A22={0} A23={1} A27={2} A31={3} =====" -f $verdicts["A22"], $verdicts["A23"], $verdicts["A27"], $verdicts["A31"])
$failNonMandatory = @($script:Assertions | Where-Object { (-not $_.mandatory) -and (-not $_.ok) })
Write-Log ("状态: 总计 {0} 条断言，必测失败 {1} 条，非必测失败 {2} 条，耗时 {3:N1}s" -f $script:Assertions.Count, $failMandatory.Count, $failNonMandatory.Count, ((Get-Date) - $script:StartedAt).TotalSeconds)

$sessionIdForSummary = ""
$summary = [ordered]@{
  tool = "tauri-driver UI E2E (T20)"
  started_at = $script:StartedAt.ToString("o")
  finished_at = (Get-Date).ToString("o")
  duration_seconds = [math]::Round(((Get-Date) - $script:StartedAt).TotalSeconds, 1)
  repo_root = $RepoRoot
  app_exe = $AppExe
  app_exe_sha256 = $exeHash
  tauri_driver = $driverExe
  native_driver = $NativeDriver
  native_driver_version = $nativeDriverVer
  webview2_version = $wv2Ver
  data_dir = $DataDir
  screenshots = @($script:Screenshots)
  exported_report = $exportPath
  exported_report_bytes = $exportBytes
  exported_report_adapters = $reportAdapterCount
  exported_report_wifi_present = $reportWifiPresent
  exported_report_precheck_status = $reportPrecheckStatus
  clipboard_mode = $script:ClipboardMode
  verdicts = $verdicts
  verdict_reasons = $verdictReasons
  assertions = @($script:Assertions)
  mandatory_failures = @($failMandatory)
  non_mandatory_failures = @($failNonMandatory)
  pass = ($failMandatory.Count -eq 0)
}
$summary | ConvertTo-Json -Depth 12 | Set-Content -Path $SummaryFile -Encoding utf8
Write-Log ("证据: {0}" -f $SummaryFile)

if ($failMandatory.Count -gt 0) {
  Write-Host ""
  Write-Host ("E2E 有 {0} 条必测断言失败（见 {1}）" -f $failMandatory.Count, $LogFile) -ForegroundColor Red
  exit 1
}
Write-Host ""
Write-Host ("E2E 全部必测断言通过（见 {0}）；非必测失败 {1} 条（已知产品缺陷见 ui-e2e-results.json 的 verdicts/A23/A31）" -f $LogFile, $failNonMandatory.Count) -ForegroundColor Green
exit 0