# 任务 C / A31：Windows 协议注册失败降级 —— 自动化仿真证据脚本。
#
# 产品行为（A31）：HKCU 写 URL 协议失败时不得阻塞启动、不得 panic，应降级为剪贴板导入并
# 在本地日志记录 protocol/failed。真实 HKCU 写失败难以安全模拟（需破坏注册表权限），
# 因此产品代码在 **debug 构建** 提供仅测试用的故障仿真钩子：
#   src-tauri/src/platform/windows/protocol.rs
#   NET_TOOL_SIMULATE_PROTOCOL_FAILURE=1 -> register_url_protocol 直接返回失败
#   （#[cfg(debug_assertions)]，release 构建不编译该分支）
#
# 本脚本：以该环境变量启动 debug exe，等待 8s，断言
#   1) 进程存活；
#   2) 主窗口标题存在且为「SDU 网络诊断工具」；
#   3) 本地日志出现 event=protocol result=failed（证明走了降级路径）；
#   4) 保存 App 窗口截图到 evidence/step1/acceptance/A31-protocol-failure-simulated.png。
# 退出码：0 = 全部断言通过；1 = 失败（如实输出失败原因，不伪造 PASS）。
#
# 前置：先构建 debug exe：
#   npm run build
#   npx tauri build --debug --no-bundle
# 用法：
#   pwsh -File scripts/acceptance/simulate-protocol-failure.ps1

[CmdletBinding()]
param(
    [string]$AppExe = "",
    [int]$WaitSeconds = 8,
    [string]$ScreenshotPath = "",
    [string]$DataDir = ""
)

$ErrorActionPreference = "Stop"
$nl = [Environment]::NewLine

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$acceptanceDir = Join-Path $repoRoot "evidence\step1\acceptance"
if ([string]::IsNullOrWhiteSpace($AppExe)) {
    $AppExe = Join-Path $repoRoot "src-tauri\target\debug\sdu-net-scanner.exe"
}
if ([string]::IsNullOrWhiteSpace($ScreenshotPath)) {
    $ScreenshotPath = Join-Path $acceptanceDir "A31-protocol-failure-simulated.png"
}
if ([string]::IsNullOrWhiteSpace($DataDir)) {
    $DataDir = Join-Path $acceptanceDir "A31-data"
}
$AppExe = [System.IO.Path]::GetFullPath($AppExe)
$ScreenshotPath = [System.IO.Path]::GetFullPath($ScreenshotPath)
$DataDir = [System.IO.Path]::GetFullPath($DataDir)
New-Item -ItemType Directory -Path $acceptanceDir -Force | Out-Null

$expectedTitle = "SDU 网络诊断工具"
$simulateEnv = "NET_TOOL_SIMULATE_PROTOCOL_FAILURE"
$dataEnv = "NET_TOOL_DATA_DIR"

$checks = New-Object System.Collections.Generic.List[object]
function Add-Check {
    param([string]$Name, [bool]$Ok, [string]$Detail)
    $checks.Add([pscustomobject]@{ name = $Name; ok = $Ok; detail = $Detail })
    $status = if ($Ok) { "PASS" } else { "FAIL" }
    Write-Output ("[{0}] {1}: {2}" -f $status, $Name, $Detail)
}

function Get-AverageBrightness {
    param($Bitmap, [int]$Step)
    $sum = 0L
    $count = 0
    for ($x = 0; $x -lt $Bitmap.Width; $x += $Step) {
        for ($y = 0; $y -lt $Bitmap.Height; $y += $Step) {
            $pixel = $Bitmap.GetPixel($x, $y)
            $sum += [int]$pixel.R + [int]$pixel.G + [int]$pixel.B
            $count += 3
        }
    }
    if ($count -eq 0) { return 0 }
    return [double]$sum / [double]$count
}

# --- 前置检查 --------------------------------------------------------------
if (-not (Test-Path -LiteralPath $AppExe)) {
    Write-Output ("FAIL precheck: 未找到 debug exe: {0}" -f $AppExe)
    Write-Output "先执行: npm run build; npx tauri build --debug --no-bundle"
    exit 1
}
Write-Output ("debug exe: {0} ({1} bytes, {2})" -f $AppExe, (Get-Item -LiteralPath $AppExe).Length, (Get-Item -LiteralPath $AppExe).LastWriteTime.ToString("o"))

# 清理上次仿真的数据目录（日志是本次证据的一部分，必须来自本次运行）
if (Test-Path -LiteralPath $DataDir) {
    Remove-Item -LiteralPath $DataDir -Recurse -Force
}
New-Item -ItemType Directory -Path $DataDir -Force | Out-Null

# 单实例插件会让第二个实例立即退出；先清理同名旧进程（本机验收环境专用）。
$existing = @(Get-Process -Name "sdu-net-scanner" -ErrorAction SilentlyContinue)
if ($existing.Count -gt 0) {
    Write-Output ("WARN: 停止 {0} 个已运行的 sdu-net-scanner 进程（避免单实例吞掉本次启动）" -f $existing.Count)
    $existing | ForEach-Object { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue }
    Start-Sleep -Milliseconds 800
}

$process = $null
$originalSimulate = $env:NET_TOOL_SIMULATE_PROTOCOL_FAILURE
$originalDataDir = $env:NET_TOOL_DATA_DIR
$startedAt = Get-Date
try {
    $env:NET_TOOL_SIMULATE_PROTOCOL_FAILURE = "1"
    $env:NET_TOOL_DATA_DIR = $DataDir
    Write-Output ("starting: {0}" -f $AppExe)
    Write-Output ("env: {0}=1, {1}={2}" -f $simulateEnv, $dataEnv, $DataDir)
    $process = Start-Process -FilePath $AppExe -PassThru
    Write-Output ("pid: {0}" -f $process.Id)

    Start-Sleep -Seconds $WaitSeconds
    $process.Refresh()

    # 1) 进程存活（A31 核心：注册失败不得阻塞/退出）
    $alive = -not $process.HasExited
    Add-Check -Name "A31-process-alive-after-wait" -Ok $alive -Detail ("pid={0}, wait={1}s, exited={2}" -f $process.Id, $WaitSeconds, $process.HasExited)

    # 等待主窗口就绪（最多再等 10s）
    $deadline = (Get-Date).AddSeconds(10)
    while ((-not $process.HasExited) -and $process.MainWindowHandle -eq [IntPtr]::Zero -and (Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 250
        $process.Refresh()
    }
    $title = ""
    if (-not $process.HasExited) {
        $title = [string]$process.MainWindowTitle
    }
    $titleOk = ($title.Trim().Length -gt 0) -and $title.Contains($expectedTitle)
    Add-Check -Name "A31-window-title-exists" -Ok $titleOk -Detail ("title={0}, expected~={1}, hwnd={2}" -f $title, $expectedTitle, $process.MainWindowHandle)

    # 2) 本地日志：注册失败已降级（event=protocol result=failed）
    $logPath = Join-Path $DataDir "logs\net-scanner.log"
    $logText = if (Test-Path -LiteralPath $logPath) { Get-Content -LiteralPath $logPath -Raw -Encoding utf8 } else { "" }
    $protocolFailed = ($logText -match "event=protocol") -and ($logText -match "result=failed")
    Add-Check -Name "A31-degraded-to-clipboard-logged" -Ok $protocolFailed -Detail ("log={0}, bytes={1}" -f $logPath, $logText.Length)

    # 3) 截图（窗口优先；失败则全屏兜底，均为真实屏幕内容）
    $screenshotOk = $false
    $screenshotDetail = ""
    if (-not $process.HasExited) {
        try {
            Add-Type -AssemblyName System.Drawing.Common -ErrorAction Stop
            try {
                Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class A31Native {
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left; public int Top; public int Right; public int Bottom; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
}
"@ -ErrorAction Stop
                $hwnd = $process.MainWindowHandle
                [A31Native]::ShowWindow($hwnd, 5) | Out-Null
                [A31Native]::SetForegroundWindow($hwnd) | Out-Null
                Start-Sleep -Milliseconds 700
                $rect = [A31Native+RECT]::new()
                $gotRect = [A31Native]::GetWindowRect($hwnd, [ref]$rect)
                $width = $rect.Right - $rect.Left
                $height = $rect.Bottom - $rect.Top
                if ($gotRect -and $width -gt 100 -and $height -gt 100) {
                    $bitmap = New-Object System.Drawing.Bitmap $width, $height
                    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
                    $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, $bitmap.Size)
                    $brightness = Get-AverageBrightness -Bitmap $bitmap -Step 32
                    $bitmap.Save($ScreenshotPath, [System.Drawing.Imaging.ImageFormat]::Png)
                    $graphics.Dispose()
                    $bitmap.Dispose()
                    $bytes = (Get-Item -LiteralPath $ScreenshotPath).Length
                    $screenshotOk = ($bytes -gt 10240) -and ($brightness -gt 20)
                    $screenshotDetail = ("window capture {0}x{1}, {2} bytes, brightness={3:N1}" -f $width, $height, $bytes, $brightness)
                }
            } catch {
                $screenshotDetail = "window capture failed: " + $_.Exception.Message
            }
            if (-not $screenshotOk) {
                # 全屏兜底：仍为真实屏幕证据，并在 detail 中标注
                Add-Type -AssemblyName System.Windows.Forms
                $bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
                $bitmap = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
                $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
                $graphics.CopyFromScreen($bounds.Left, $bounds.Top, 0, 0, $bitmap.Size)
                $brightness = Get-AverageBrightness -Bitmap $bitmap -Step 64
                $bitmap.Save($ScreenshotPath, [System.Drawing.Imaging.ImageFormat]::Png)
                $graphics.Dispose()
                $bitmap.Dispose()
                $bytes = (Get-Item -LiteralPath $ScreenshotPath).Length
                $screenshotOk = ($bytes -gt 10240) -and ($brightness -gt 20)
                $screenshotDetail = ("screen capture {0}x{1}, {2} bytes, brightness={3:N1} (window rect unavailable: {4})" -f $bounds.Width, $bounds.Height, $bytes, $brightness, $screenshotDetail)
            }
        } catch {
            $screenshotDetail = "screenshot failed: " + $_.Exception.Message
        }
    } else {
        $screenshotDetail = "process exited before screenshot"
    }
    Add-Check -Name "A31-screenshot-saved" -Ok $screenshotOk -Detail ("{0}; path={1}" -f $screenshotDetail, $ScreenshotPath)
} finally {
    try {
        if ($null -ne $process -and -not $process.HasExited) {
            Write-Output ("stopping pid {0}" -f $process.Id)
            Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
            Start-Sleep -Milliseconds 300
        }
        if ($null -eq $originalSimulate) {
            Remove-Item Env:NET_TOOL_SIMULATE_PROTOCOL_FAILURE -ErrorAction SilentlyContinue
        } else {
            $env:NET_TOOL_SIMULATE_PROTOCOL_FAILURE = $originalSimulate
        }
        if ($null -eq $originalDataDir) {
            Remove-Item Env:NET_TOOL_DATA_DIR -ErrorAction SilentlyContinue
        } else {
            $env:NET_TOOL_DATA_DIR = $originalDataDir
        }
    } catch {
        Write-Output ("WARN cleanup: {0}" -f $_.Exception.Message)
    }
}

$failed = @($checks | Where-Object { -not $_.ok })
$elapsed = [int]((Get-Date) - $startedAt).TotalMilliseconds
$conclusion = [ordered]@{
    case = "A31"
    scenario = "Windows URL 协议注册失败 -> 降级为剪贴板导入（debug-only 仿真）"
    app_exe = $AppExe
    wait_seconds = $WaitSeconds
    elapsed_ms = $elapsed
    checks = $checks.ToArray()
    screenshot = $ScreenshotPath
    log_file = (Join-Path $DataDir "logs\net-scanner.log")
    verdict = if ($failed.Count -eq 0) { "PASS(A31-automated-simulation)" } else { "FAIL" }
    note = "debug 构建通过 NET_TOOL_SIMULATE_PROTOCOL_FAILURE=1 仿真 HKCU 写失败；release 不编译该分支，真实 HKCU 拦截仍需实机人工复核（acceptance-matrix §2）"
}
Write-Output ""
Write-Output "===== A31 结论 ====="
Write-Output ($conclusion | ConvertTo-Json -Depth 6)
if ($failed.Count -gt 0) {
    exit 1
}
exit 0
