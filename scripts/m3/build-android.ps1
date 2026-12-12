<#
.SYNOPSIS
  M3/T22 Android 构建脚本：x86_64 debug（AVD 验收）+ aarch64 release（发布候选），
  记录 APK 路径 / 大小 / SHA-256 到 evidence/step1/m3/apk-sha256.txt。
.DESCRIPTION
  依赖已验证的构建链路（docs/step1/tasks.md 9.1 / evidence/step1/android-poc.md）：
  - PATH 前置 npm.bat shim（Tauri Gradle rust 插件在 Windows 上调用 npm.bat）；
  - CI=true（非交互）；NDK 29.0.13846066 / Gradle wrapper 9.9.2 / JBR 25 已就绪；
  - gen/android 为 CLI 生成物（.gitignore），不入库；插件/清单由 build.rs 自动注入。
.NOTES
  证据：evidence/step1/m3/build.log、apk-sha256.txt。
#>
param(
  [string]$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path,
  [string]$EvidenceDir = "",
  [switch]$SkipRelease
)
$ErrorActionPreference = "Stop"
$shim = "F:\sdu-ticket-system\.test-tools\shim"
if (Test-Path $shim) { $env:PATH = "$shim;$env:PATH" } else { Write-Warning "npm.bat shim 不存在：$shim" }
$env:CI = "true"
if (-not $EvidenceDir) { $EvidenceDir = Join-Path $RepoRoot "evidence\step1\m3" }
New-Item -ItemType Directory -Force -Path $EvidenceDir | Out-Null
$log = Join-Path $EvidenceDir "build.log"
Set-Content -Path $log -Value ""
function Log([string]$message) {
  $line = "[{0}] {1}" -f (Get-Date -Format "yyyy-MM-dd HH:mm:ss"), $message
  Write-Host $line
  Add-Content -Path $log -Value $line
}
function Record-Apk([string]$label, [string]$apkPath, [string]$append) {
  if (-not (Test-Path $apkPath)) { throw "APK 不存在: $apkPath" }
  $item = Get-Item $apkPath
  $hash = (Get-FileHash -Algorithm SHA256 -Path $apkPath).Hash
  $lines = @(
    "label=$label",
    "path=$($item.FullName)",
    "bytes=$($item.Length)",
    "sha256=$hash",
    "built_at=$((Get-Date).ToString('o'))",
    ""
  )
  $block = $lines -join [Environment]::NewLine
  Add-Content -Path $append -Value $block
  Write-Host $block
}
$shaFile = Join-Path $EvidenceDir "apk-sha256.txt"
$header = @(
  "# M3 Android 构建产物（T22）",
  "# gradle: 9.9.2 (wrapper) / ndk: 29.0.13846066 / sdk: 37",
  ""
) -join [Environment]::NewLine
Set-Content -Path $shaFile -Value $header
Push-Location $RepoRoot
try {
  Log "1/3 前端构建（npm run build）"
  & npm run build 2>&1 | Tee-Object -FilePath $log -Append | Select-Object -Last 3
  if ($LASTEXITCODE -ne 0) { throw "npm run build 失败" }

  Log "2/3 Android debug x86_64（AVD 验收用）"
  & npx tauri android build --debug --target x86_64 2>&1 | Tee-Object -FilePath $log -Append | Select-Object -Last 4
  if ($LASTEXITCODE -ne 0) { throw "tauri android build --debug --target x86_64 失败" }
  Record-Apk "x86_64 debug universal" (Join-Path $RepoRoot "src-tauri\gen\android\app\build\outputs\apk\universal\debug\app-universal-debug.apk") $shaFile

  if (-not $SkipRelease) {
    Log "3/3 Android release aarch64（发布候选；签名由发布流程管理）"
    # D40：Step 1 未提供正式默认服务域名，release 构建需显式声明「允许无默认地址」并记录。
    if (-not $env:NET_TOOL_DEFAULT_BASE_URL) {
      $env:NET_TOOL_ALLOW_NO_BASE_URL = "1"
      Log "D40：未注入 NET_TOOL_DEFAULT_BASE_URL，设置 NET_TOOL_ALLOW_NO_BASE_URL=1（默认地址由发布/运维注入）"
    }
    & npx tauri android build --target aarch64 2>&1 | Tee-Object -FilePath $log -Append | Select-Object -Last 8
    $releaseExit = $LASTEXITCODE
    $releaseApk = Get-ChildItem (Join-Path $RepoRoot "src-tauri\gen\android\app\build\outputs\apk") -Recurse -Filter "*release*.apk" -ErrorAction SilentlyContinue |
      Select-Object -First 1
    if ($releaseExit -ne 0 -or $null -eq $releaseApk) {
      Add-Content -Path $shaFile -Value (@("label=aarch64 release", "result=BUILD_FAILED exit=$releaseExit", "") -join [Environment]::NewLine)
      Log "release aarch64 构建失败/未产出 APK（exit=$releaseExit）"
    } else {
      Record-Apk "aarch64 release" $releaseApk.FullName $shaFile
    }
  }
  Log "构建完成；APK 摘要：$shaFile"
} finally {
  Pop-Location
}
