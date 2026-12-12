#requires -Version 7.0
<#
.SYNOPSIS
    Windows 打包脚本（T02 占位入口）。

.DESCRIPTION
    Step 1 T02 仅保留打包入口与参数约定；Win11（系统 WebView2）与
    Win10（内置 WebView2）双变体打包、产物 SHA-256 与版本登记在 T19 实现（D41）。
    本脚本在 T02 阶段不生成任何交付产物。

.PARAMETER Variant
    打包变体：win11（系统 WebView2）或 win10（内置 WebView2）。

.PARAMETER OutputDir
    产物输出目录（相对仓库根）。
#>
[CmdletBinding()]
param(
    [ValidateSet("win11", "win10")]
    [string]$Variant = "win11",
    [string]$OutputDir = "artifacts/windows"
)

Write-Host ("package-win.ps1 为 T02 占位脚本：variant={0}, output={1}" -f $Variant, $OutputDir) -ForegroundColor Yellow
Write-Error "Windows 打包在 T19 实现：T02 阶段请勿调用本脚本生成交付物。"
exit 2
