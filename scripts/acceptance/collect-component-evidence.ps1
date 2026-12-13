# 任务 B（验收证据补强）：为 PARTIAL 项自动收集「已自动覆盖部分」的组件测试证据。
#
# 背景：acceptance-matrix 中 A04/A05/A06/A11/A13/A16/A25/A29/A30 为 PARTIAL
# （自动/组件验证通过、实机人工项未做）。本脚本按测试名过滤运行对应的 Rust(nextest)
# 与 Vitest 用例，把真实命令、时间、exit code、关键断言输出写入
# evidence/step1/acceptance/component-evidence.txt，供 test-plan/acceptance-matrix 引用。
#
# 用法（仓库根目录或任意目录均可）：
#   pwsh -File scripts/acceptance/collect-component-evidence.ps1
# 退出码：0 = 全部目标测试通过；1 = 有失败（证据文件仍会写入，便于定位）。
#
# 说明：不修改产品代码；不伪造结果。A11 的 ignored 端到端用例若无 M1_CONFIG 会打印
# SKIP（用例以通过返回），证据中如实标注该环境前提。

[CmdletBinding()]
param(
    [string]$EvidenceFile = ""
)

$ErrorActionPreference = "Stop"

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$tauriDir = Join-Path $repoRoot "src-tauri"
if ([string]::IsNullOrWhiteSpace($EvidenceFile)) {
    $EvidenceFile = Join-Path $repoRoot "evidence\step1\acceptance\component-evidence.txt"
}
$EvidenceFile = [System.IO.Path]::GetFullPath($EvidenceFile)
$evidenceDir = Split-Path -Parent $EvidenceFile
if (-not (Test-Path -LiteralPath $evidenceDir)) {
    New-Item -ItemType Directory -Path $evidenceDir -Force | Out-Null
}

$script:Passed = 0
$script:Failed = 0
$script:FailedIds = New-Object System.Collections.Generic.List[string]
$nl = [Environment]::NewLine

function Write-Evidence {
    param([string]$Text = "")
    Add-Content -LiteralPath $EvidenceFile -Value $Text -Encoding utf8
}

function Get-ToolVersion {
    param([string]$Command, [string[]]$Arguments)
    try {
        $output = & $Command @Arguments 2>&1 | Select-Object -First 1
        return ("{0}" -f $output).Trim()
    } catch {
        return "unavailable"
    }
}

function Invoke-RecordedStep {
    param(
        [string]$Id,
        [string]$AItems,
        [string]$CommandLine,
        [string]$WorkDir,
        [scriptblock]$Action,
        [string]$KeyPattern = "PASS|FAIL|Tests|Test Files|passed|failed|SKIP"
    )
    $started = Get-Date
    Write-Evidence $nl
    Write-Evidence "=================================================================="
    Write-Evidence ("[{0}] {1}" -f $Id, $AItems)
    Write-Evidence ("command: {0}" -f $CommandLine)
    Write-Evidence ("workdir: {0}" -f $WorkDir)
    Write-Evidence ("started_at: {0}" -f $started.ToString("o"))
    Push-Location -LiteralPath $WorkDir
    try {
        $raw = & $Action 2>&1 | ForEach-Object { "$_" }
        $exitCode = $LASTEXITCODE
    } finally {
        Pop-Location
    }
    $text = ($raw -join $nl)
    $elapsed = [int]((Get-Date) - $started).TotalMilliseconds
    Write-Evidence ("exit_code: {0}" -f $exitCode)
    Write-Evidence ("duration_ms: {0}" -f $elapsed)
    Write-Evidence "----- raw output -----"
    if ([string]::IsNullOrWhiteSpace($text)) {
        Write-Evidence "(empty output)"
    } else {
        Write-Evidence $text
    }
    Write-Evidence "----- key assertion lines -----"
    $keyLines = @($text -split "\r?\n" | Where-Object { $_ -match $KeyPattern } | Select-Object -First 40)
    if ($keyLines.Count -gt 0) {
        Write-Evidence ($keyLines -join $nl)
    } else {
        Write-Evidence "(no matching key lines)"
    }
    if ($exitCode -eq 0) {
        $script:Passed += 1
        Write-Evidence "RESULT: PASS"
    } else {
        $script:Failed += 1
        $script:FailedIds.Add($Id)
        Write-Evidence "RESULT: FAIL"
    }
}

function Invoke-NextestStep {
    param([string]$Id, [string]$AItems, [string]$Filter)
    $commandLine = 'cargo nextest run --workspace --no-fail-fast -E "' + $Filter + '"'
    $action = { cargo nextest run --workspace --no-fail-fast -E $Filter }.GetNewClosure()
    Invoke-RecordedStep -Id $Id -AItems $AItems -CommandLine $commandLine -WorkDir $tauriDir -Action $action
}

function Invoke-VitestStep {
    param([string]$Id, [string]$AItems, [string[]]$TestPaths)
    $commandLine = "npm run test -- " + ($TestPaths -join " ")
    $action = { npm run test -- @TestPaths }.GetNewClosure()
    Invoke-RecordedStep -Id $Id -AItems $AItems -CommandLine $commandLine -WorkDir $repoRoot -Action $action
}

# ---------------------------------------------------------------------------
# 证据文件头（命令/环境/时间）
# ---------------------------------------------------------------------------
Set-Content -LiteralPath $EvidenceFile -Value "" -Encoding utf8
Write-Evidence "# 组件测试证据（任务 B：PARTIAL 项「已自动覆盖部分」）"
Write-Evidence ("generated_at: {0}" -f (Get-Date).ToString("o"))
Write-Evidence ("repo_root: {0}" -f $repoRoot)
Write-Evidence ("host: {0}" -f $env:COMPUTERNAME)
Write-Evidence ("git_head: {0}" -f ((& git -C $repoRoot rev-parse --short HEAD 2>&1) -join " "))
Write-Evidence ("git_branch: {0}" -f ((& git -C $repoRoot branch --show-current 2>&1) -join " "))
Write-Evidence ("git_status: {0}" -f (((& git -C $repoRoot status --porcelain 2>&1) -join "; ") -replace "^$", "(clean)"))
Write-Evidence ("rustc: {0}" -f (Get-ToolVersion "rustc" @("--version")))
Write-Evidence ("cargo-nextest: {0}" -f (Get-ToolVersion "cargo" @("nextest", "--version")))
Write-Evidence ("node: {0}" -f (Get-ToolVersion "node" @("--version")))
Write-Evidence ("npm: {0}" -f (Get-ToolVersion "npm" @("--version")))
Write-Evidence ""
Write-Evidence "对应验收项：A04 预检四态 / A05 无无线网卡 / A06 权限被拒 / A11 上传失败兜底 /"
Write-Evidence "             A13 配置损坏过期 / A16 报告超 2MB / A25 配置签名篡改 /"
Write-Evidence "             A29 单配置覆盖清除 / A30 默认服务地址更新。"
Write-Evidence "口径：本证据只覆盖这些 PARTIAL 项的自动/组件部分；实机人工项仍按 acceptance-matrix §2 待补。"

# ---------------------------------------------------------------------------
# 执行记录（nextest -E 'test(substring)' 按用例名过滤；Vitest 按测试文件过滤）
# ---------------------------------------------------------------------------
Write-Evidence ""
Write-Evidence "## 执行记录"

Invoke-NextestStep -Id "A04-rust" -AItems "A04 预检四态（ok/A/B/C）Rust 组件测试" -Filter 'test(classifies_campus_no_internet_as_a) or test(classifies_terminal_config_as_b) or test(classifies_gateway_down_as_c) or test(classifies_campus_service_down_as_a) or test(classifies_all_ok_as_ok) or test(collects_snapshot_with_precheck_a) or test(collects_snapshot_with_precheck_c_when_gateway_down)'
Invoke-VitestStep -Id "A04-vitest" -AItems "A04 预检四态前端文案（D44 第 4 态 ok、A/B/C 不变）" -TestPaths @("src/copy.test.ts", "src/views/result-step.test.ts")
Invoke-NextestStep -Id "A05-rust" -AItems "A05 无无线网卡（no_hardware 降级 + 契约形状）" -Filter 'test(wifi_snapshot_degradation_states) or test(wifi_snapshot_is_contract_shaped)'
Invoke-VitestStep -Id "A05-vitest" -AItems "A05 无无线网卡前端文案（B3 无无线网卡）" -TestPaths @("src/views/result-step.test.ts")
Invoke-NextestStep -Id "A06-rust" -AItems "A06 权限被拒（scan_status=denied 降级）" -Filter 'test(wifi_snapshot_degradation_states)'
Invoke-VitestStep -Id "A06-vitest" -AItems "A06 权限被拒前端文案（B4 权限被拒）" -TestPaths @("src/views/result-step.test.ts")
Invoke-NextestStep -Id "A11-rust-mock" -AItems "A11 上传失败兜底（mock 失败导出合法报告 + pending 保留）" -Filter 'test(mock_upload_failure_exports_valid_report_json) or test(upload_failure_keeps_pending_and_returns_saved_path) or test(exports_report_file)'
Invoke-RecordedStep -Id "A11-rust-ignored-e2e" -AItems "A11 ignored 端到端（需 M1_CONFIG；缺失时 SKIP 并如实标注）" -CommandLine 'cargo nextest run --workspace --run-ignored only --no-fail-fast -E "test(upload_failure_falls_back_to_saved_report_file)"' -WorkDir $tauriDir -Action { cargo nextest run --workspace --run-ignored only --no-fail-fast -E "test(upload_failure_falls_back_to_saved_report_file)" }
Invoke-NextestStep -Id "A13-rust" -AItems "A13 配置损坏/过期（篡改/过期/不安全地址拒绝、原配置不变）" -Filter 'test(corrupted_config_reports_invalid) or test(expired_config_reports_expired) or test(unsafe_http_server_reports_invalid) or test(rejects_expired_config_with_valid_signature) or test(rejects_tampered_offline_envelope)'
Invoke-VitestStep -Id "A13-vitest" -AItems "A13 配置损坏/过期前端（导入失败不覆盖原配置）" -TestPaths @("src/views/app.test.ts")
Invoke-NextestStep -Id "A16-rust" -AItems "A16 报告超 2MB（裁剪到 <=2MB + canonical + float 拒绝）" -Filter 'test(trims_oversized_report_under_limit) or test(arbitrary_report_is_trimmed_to_limit_and_canonical) or test(report_with_float_is_rejected) or test(canonical_rejects_any_float)'
Invoke-NextestStep -Id "A25-rust" -AItems "A25 配置签名篡改（payload/sig/kid/单字节篡改拒绝）" -Filter 'test(rejects_tampered_payload) or test(rejects_tampered_signature) or test(rejects_unknown_kid) or test(tampered_envelope_is_always_rejected) or test(rejects_tampered_offline_envelope)'
Invoke-VitestStep -Id "A25-vitest" -AItems "A25 配置签名篡改前端文案（验签失败提示）" -TestPaths @("src/views/app.test.ts")
Invoke-NextestStep -Id "A29-rust" -AItems "A29 单配置覆盖/清除（save/load/clear 单一配置）" -Filter 'test(save_load_clear_roundtrip) or test(missing_config_means_standalone)'
Invoke-VitestStep -Id "A29-vitest" -AItems "A29 单配置覆盖/清除前端（设置页清除回到独立模式）" -TestPaths @("src/views/app.test.ts")
Invoke-NextestStep -Id "A30-rust" -AItems "A30 默认服务地址更新（仅 https 持久化/版本响应）" -Filter 'test(persists_https_default_base_url) or test(server_hint_validation) or test(parses_version_response) or test(builds_version_url_with_query) or test(checks_via_loopback_server)'
Invoke-VitestStep -Id "A30-vitest" -AItems "A30 默认服务地址更新前端（default_base_url=null 时版本检查正常）" -TestPaths @("src/views/app.test.ts")

# ---------------------------------------------------------------------------
# 汇总
# ---------------------------------------------------------------------------
Write-Evidence ""
Write-Evidence "## 汇总"
Write-Evidence ("total_steps: {0}" -f ($script:Passed + $script:Failed))
Write-Evidence ("passed: {0}" -f $script:Passed)
Write-Evidence ("failed: {0}" -f $script:Failed)
if ($script:Failed -gt 0) {
    Write-Evidence ("failed_ids: {0}" -f ($script:FailedIds -join ", "))
} else {
    Write-Evidence "failed_ids: (none)"
}
Write-Evidence ("finished_at: {0}" -f (Get-Date).ToString("o"))
Write-Evidence ("evidence_file: {0}" -f $EvidenceFile)

Write-Output ("component evidence written: {0}" -f $EvidenceFile)
Write-Output ("steps: passed={0} failed={1}" -f $script:Passed, $script:Failed)
if ($script:Failed -gt 0) {
    Write-Output ("failed_ids: {0}" -f ($script:FailedIds -join ", "))
    exit 1
}
exit 0
