<#
.SYNOPSIS
  T19 Windows 打包：产物 zip（win11 变体 = 系统 WebView2；win10 变体 = 内置固定版 WebView2，D41/D23）。
.DESCRIPTION
  免安装便携包：exe + 说明 + （win10）webview2 固定运行时目录 + 启动脚本。
  - win11：系统 WebView2（Win10 1809+ 若已装 Evergreen WebView2 也可用）
  - win10：内置固定版 WebView2（需 -WebView2RuntimeDir 或 -DownloadWebView2 下载），启动脚本设置 WEBVIEW2_BROWSER_EXECUTABLE_FOLDER
  产物与 SHA-256 写入 evidence/step1/build/。
.PARAMETER Variant
  win11 | win10 | both（默认 both，win10 若无运行时则跳过并如实标注）
#>
param(
  [ValidateSet("win11","win10","both")][string]$Variant = "both",
  [string]$WebView2RuntimeDir = "",
  [switch]$DownloadWebView2,
  [string]$OutDir = ""
)
$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot
if (-not $OutDir) { $OutDir = Join-Path $repo "evidence\step1\build" }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$log = Join-Path $OutDir "package-win.log"
function Log([string]$m) { $line = "[{0}] {1}" -f (Get-Date -Format "HH:mm:ss"), $m; Write-Host $line; Add-Content -Path $log -Value $line }
Set-Content -Path $log -Value ""

# D40：release 构建必须显式注入 NET_TOOL_DEFAULT_BASE_URL；Step 1 尚无正式域名，
# 未注入时显式设置 NET_TOOL_ALLOW_NO_BASE_URL=1（构建期校验放行）并如实记录。
if (-not $env:NET_TOOL_DEFAULT_BASE_URL) {
  if (-not $env:NET_TOOL_ALLOW_NO_BASE_URL) { $env:NET_TOOL_ALLOW_NO_BASE_URL = "1" }
  Log "D40: 未注入 NET_TOOL_DEFAULT_BASE_URL（Step 1 无正式域名），使用 NET_TOOL_ALLOW_NO_BASE_URL=1；正式发布必须注入 https 域名"
} else { Log "D40: NET_TOOL_DEFAULT_BASE_URL=$env:NET_TOOL_DEFAULT_BASE_URL" }
Log "1) 构建前端 + Tauri release（--no-bundle）"
Push-Location $repo
try {
  & npm run build 2>&1 | Tee-Object -FilePath $log -Append | Select-Object -Last 2
  if ($LASTEXITCODE -ne 0) { throw "前端构建失败" }
  & npx tauri build --no-bundle 2>&1 | Tee-Object -FilePath $log -Append | Select-Object -Last 12
  if ($LASTEXITCODE -ne 0) { throw "tauri build 失败" }
} finally { Pop-Location }
$exe = Join-Path $repo "src-tauri\target\release\sdu-net-scanner.exe"
if (-not (Test-Path $exe)) { throw "未找到 release exe: $exe" }
Log "exe: $exe ($((Get-Item $exe).Length) bytes)"
$version = (Get-Content (Join-Path $repo "package.json") -Raw | ConvertFrom-Json).version

function New-Variant([string]$name, [string]$variant, [string]$webviewDir) {
  $stage = Join-Path $OutDir ("stage-" + $variant)
  if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
  New-Item -ItemType Directory -Force -Path $stage | Out-Null
  Copy-Item $exe (Join-Path $stage "sdu-net-scanner.exe")
  $readme = @(
    "SDU 网络诊断工具 v$version（$variant 变体，免安装）",
    "",
    "1. 解压到任意目录（路径不要含中文/空格更稳妥）。",
    "2. 双击 sdu-net-scanner.exe 运行。",
    "3. 到工单页复制配置后，在工具内「从剪贴板导入」（或点击 sdunetscanner:// 链接）。",
    "",
    "本工具未做代码签名，Windows SmartScreen 可能提示；选择 更多信息 -> 仍要运行。",
    "隐私：采集网卡/WiFi/位置/系统信息并上传到你导入的工单，不读取账号密码。"
  )
  if ($variant -eq "win10") {
    $readme += ""
    $readme += "Win10 变体：内置 WebView2 固定版运行时（webview2 目录）。请使用 启动-Win10.cmd 运行。"
  }
  Set-Content -Path (Join-Path $stage "使用说明.txt") -Value ($readme -join "`r`n") -Encoding utf8
  if ($webviewDir) {
    Copy-Item -Recurse $webviewDir (Join-Path $stage "webview2")
    $launcher = @(
      '@echo off',
      'set WEBVIEW2_BROWSER_EXECUTABLE_FOLDER=%~dp0webview2',
      'start "" "%~dp0sdu-net-scanner.exe"'
    )
    Set-Content -Path (Join-Path $stage "启动-Win10.cmd") -Value ($launcher -join "`r`n") -Encoding ascii
  }
  $zip = Join-Path $OutDir ("sdu-net-scanner-v$version-" + $variant + "-x64.zip")
  if (Test-Path $zip) { Remove-Item -Force $zip }
  Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $zip -CompressionLevel Optimal
  $hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
  $size = (Get-Item $zip).Length
  Log ("产物: {0}  bytes={1}  sha256={2}" -f $zip, $size, $hash)
  return [pscustomobject]@{ variant = $variant; zip = $zip; bytes = $size; sha256 = $hash; webview2 = [bool]$webviewDir }
}

$results = @()
if ($Variant -in @("win11","both")) { $results += New-Variant "win11" "win11" "" }
if ($Variant -in @("win10","both")) {
  $runtime = $WebView2RuntimeDir
  if (-not $runtime -and $DownloadWebView2) {
    Log "下载 WebView2 固定版运行时（Microsoft 官方链接）…"
    $cab = Join-Path $env:TEMP "Microsoft.WebView2.FixedVersionRuntime.x64.cab"
    Invoke-WebRequest -Uri "https://go.microsoft.com/fwlink/?linkid=2126014" -OutFile $cab -UseBasicParsing
    $expand = Join-Path $OutDir "webview2-fixed"
    if (Test-Path $expand) { Remove-Item -Recurse -Force $expand }
    New-Item -ItemType Directory -Force -Path $expand | Out-Null
    & expand.exe $cab -F:* $expand | Out-Null
    $runtime = (Get-ChildItem $expand -Directory | Select-Object -First 1).FullName
    Log "固定版运行时: $runtime"
  }
  if ($runtime -and (Test-Path $runtime)) { $results += New-Variant "win10" "win10" $runtime }
  else { Log "win10 变体跳过：未提供 -WebView2RuntimeDir/-DownloadWebView2（D41：如实标注未构建，不伪造）" }
}
$meta = [pscustomobject]@{
  built_at = (Get-Date -Format o); variant = $Variant; exe_bytes = (Get-Item $exe).Length;
  version = $version; artifacts = $results;
  note = "win10 变体需内置 WebView2 固定版运行时；本仓库不提交运行时二进制（体积大），打包机按需下载。";
  base_url_injected = $env:NET_TOOL_DEFAULT_BASE_URL;
  allow_no_base_url = $env:NET_TOOL_ALLOW_NO_BASE_URL
}
$metaPath = Join-Path $OutDir "build-meta.json"
$meta | ConvertTo-Json -Depth 6 | Set-Content -Path $metaPath -Encoding utf8
Log "元数据: $metaPath"
Log "完成"