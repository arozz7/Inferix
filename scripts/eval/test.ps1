# Self-tests of the model tests. No GPU, model or network is needed.
#   .\scripts\eval\test.ps1          quick tests
#   .\scripts\eval\test.ps1 -Slow    adds the tests that build with cargo
# Run it after changing anything under scripts/eval.
param([switch]$Slow)

$before = $env:EVAL_SLOW
$env:EVAL_SLOW = if ($Slow) { '1' } else { '' }
Push-Location $PSScriptRoot
try {
    python -B -m unittest discover -b -s tests -t .
    $code = $LASTEXITCODE
} finally {
    Pop-Location
    $env:EVAL_SLOW = $before
}
exit $code
