# verify.ps1 - Run every local check and stop at the first failure.
#
# Checks: formatting, lint (warnings are errors), build, tests, file sizes.
# Run before every push:
#   powershell -ExecutionPolicy Bypass -File scripts/dev/verify.ps1

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$SoftLineLimit = 600
$HardLineLimit = 900
$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "../..")

function Invoke-Check {
    param([string]$Name, [string[]]$CargoArgs)
    Write-Host "`n==> $Name" -ForegroundColor Cyan
    & cargo @CargoArgs
    if ($LASTEXITCODE -ne 0) {
        Write-Host "FAILED: $Name" -ForegroundColor Red
        exit 1
    }
}

function Test-FileSizes {
    Write-Host "`n==> File sizes" -ForegroundColor Cyan
    $tooLarge = $false
    foreach ($file in Get-ChildItem -Path (Join-Path $RepoRoot "src") -Recurse -Filter *.rs) {
        $lines = @(Get-Content -LiteralPath $file.FullName).Count
        if ($lines -gt $HardLineLimit) {
            Write-Host "FAIL $($file.Name): $lines lines (limit $HardLineLimit)" -ForegroundColor Red
            $tooLarge = $true
        } elseif ($lines -gt $SoftLineLimit) {
            Write-Host "WARN $($file.Name): $lines lines (consider splitting)" -ForegroundColor Yellow
        }
    }
    if ($tooLarge) {
        exit 1
    }
}

Push-Location $RepoRoot
try {
    Invoke-Check "Format" @("fmt", "--all", "--", "--check")
    Invoke-Check "Lint" @("clippy", "--all-targets", "--", "-D", "warnings")
    Invoke-Check "Build" @("build")
    Invoke-Check "Tests" @("test")
    Test-FileSizes
    Write-Host "`nAll checks passed." -ForegroundColor Green
} finally {
    Pop-Location
}
