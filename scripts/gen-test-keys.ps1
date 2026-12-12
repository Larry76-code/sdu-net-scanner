<#
.SYNOPSIS
  Generate Step 1 local test keys (outside repo) and cross-language contract vectors.
.DESCRIPTION
  Private material goes to F:\sdu-ticket-system\.test-secrets\test-keys.json (NOT in any repo).
  Committed artifacts: contract/vectors/canonical-json.json, config-envelope.test.json,
  token-format.test.json, evidence/step1/keys-fingerprint.txt (public info only).
.PARAMETER Force
  Regenerate keys (invalidates existing vectors' signatures).
#>
param([switch]$Force)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$py = "F:\SDU-Ticket-System\sdu-ticket-system\.venv\Scripts\python.exe"
if (-not (Test-Path $py)) { throw "python not found: $py" }
$args2 = @((Join-Path $repo "scripts\contract_vectors.py"))
if ($Force) { $args2 += "--force" }
& $py @args2
if ($LASTEXITCODE -ne 0) { throw "contract_vectors.py failed: $LASTEXITCODE" }
Write-Host "test keys + vectors generated. Private keys are outside the repo; nothing secret was committed."
