#requires -Version 7.0
<#
.SYNOPSIS
    T02 静态门禁：串联前端构建与 Rust 静态检查。

.DESCRIPTION
    执行顺序（Tauri 编译期需要前端产物 dist/，因此先构建前端）：
      1. npm install（仅当 node_modules 缺失）
      2. npm run build（tsc --noEmit + vite build，生成 dist/）
      3. cargo fmt --check
      4. cargo clippy --all-targets -- -D warnings
      5. cargo nextest run（未安装时回退 cargo test --all-targets）
      6. npx tsc --noEmit
      7. npx eslint .
      8. npx prettier --check .
    任一步失败不中断后续步骤，最后汇总并以非 0 退出。

.PARAMETER SkipInstall
    跳过 npm install（node_modules 已存在时使用）。

.PARAMETER SkipFrontendBuild
    跳过前端构建；dist/ 不存在时 Rust 编译会失败（Tauri 上下文需要）。
#>
[CmdletBinding()]
param(
    [switch]$SkipInstall,
    [switch]$SkipFrontendBuild
)

$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot
$results = [System.Collections.Generic.List[object]]::new()
$exitCode = 0

function Invoke-Step {
    param(
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][scriptblock]$Action,
        [string]$SkipReason = ""
    )

    if ($SkipReason) {
        Write-Host "[SKIP] $Name - $SkipReason" -ForegroundColor Yellow
        $results.Add([pscustomobject]@{ Step = $Name; Status = "SKIP"; Detail = $SkipReason })
        return
    }

    Write-Host "[RUN ] $Name" -ForegroundColor Cyan
    $global:LASTEXITCODE = 0
    $watch = [System.Diagnostics.Stopwatch]::StartNew()
    try {
        & $Action
        if ($LASTEXITCODE -ne 0) {
            throw "exit code $LASTEXITCODE"
        }
        $watch.Stop()
        $seconds = [math]::Round($watch.Elapsed.TotalSeconds, 1)
        $results.Add([pscustomobject]@{ Step = $Name; Status = "PASS"; Detail = "$seconds s" })
        Write-Host "[PASS] $Name ($seconds s)" -ForegroundColor Green
    }
    catch {
        $watch.Stop()
        $seconds = [math]::Round($watch.Elapsed.TotalSeconds, 1)
        $detail = $_.Exception.Message
        $results.Add([pscustomobject]@{ Step = $Name; Status = "FAIL"; Detail = $detail })
        Write-Host "[FAIL] $Name ($seconds s): $detail" -ForegroundColor Red
    }
}

Push-Location $repoRoot
try {
    $nodeModules = Join-Path $repoRoot "node_modules"
    if ($SkipInstall) {
        Invoke-Step -Name "npm install" -Action {} -SkipReason "-SkipInstall"
    }
    elseif (Test-Path $nodeModules) {
        Invoke-Step -Name "npm install" -Action {} -SkipReason "node_modules 已存在（重装请先删除）"
    }
    else {
        Invoke-Step -Name "npm install" -Action { npm install --no-audit --no-fund }
    }

    if ($SkipFrontendBuild) {
        Invoke-Step -Name "npm run build" -Action {} -SkipReason "-SkipFrontendBuild"
    }
    else {
        Invoke-Step -Name "npm run build" -Action { npm run build }
    }

    Invoke-Step -Name "cargo fmt --check" -Action { cargo fmt --manifest-path src-tauri/Cargo.toml --check }
    Invoke-Step -Name "cargo clippy" -Action { cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings }

    if ($null -ne (Get-Command cargo-nextest -ErrorAction SilentlyContinue)) {
        Invoke-Step -Name "cargo nextest run" -Action { cargo nextest run --manifest-path src-tauri/Cargo.toml }
    }
    else {
        Invoke-Step -Name "cargo test" -Action { cargo test --manifest-path src-tauri/Cargo.toml --all-targets }
    }

    Invoke-Step -Name "npx tsc --noEmit" -Action { npx tsc --noEmit }
    Invoke-Step -Name "npx eslint ." -Action { npx eslint . }
    Invoke-Step -Name "npx prettier --check ." -Action { npx prettier --check . }

    Write-Host ""
    Write-Host "==== 静态门禁汇总 ====" -ForegroundColor Cyan
    $results | Format-Table -AutoSize

    $failed = @($results | Where-Object { $_.Status -eq "FAIL" })
    if ($failed.Count -gt 0) {
        Write-Host ("静态门禁失败：{0} 步失败" -f $failed.Count) -ForegroundColor Red
        $exitCode = 1
    }
    else {
        Write-Host "静态门禁通过" -ForegroundColor Green
    }
}
finally {
    Pop-Location
}

exit $exitCode
