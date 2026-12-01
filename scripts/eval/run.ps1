# Run a model test stage, for example:
#   .\scripts\eval\run.ps1 sweep --results sweep-1 LFM3-1.7B
#   .\scripts\eval\run.ps1 --help
# See docs/testing.md. There is no param block, so every argument reaches the script.
python -I -B "$PSScriptRoot/evaluate.py" @args
exit $LASTEXITCODE
