# Quantize a model from its safetensors, for example:
#   .\scripts\quantize\run.ps1 ibm-granite/granite-4.2-8b --type Q6_K
#   .\scripts\quantize\run.ps1 --help
# See docs/quantizing.md. There is no param block, so every argument reaches the script.
python -E -s -B "$PSScriptRoot/quantize.py" @args
exit $LASTEXITCODE
