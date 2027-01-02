# setup.ps1 - Fetch the llama.cpp source of one release and make the converter's Python
# environment. Run once per llama.cpp release you quantize with:
#   powershell -ExecutionPolicy Bypass -File scripts/quantize/setup.ps1 -Tag b13865 -ToolsDir D:\llama\tools
param(
    [Parameter(Mandatory)][ValidatePattern('^b\d+$')][string]$Tag,
    [Parameter(Mandatory)][string]$ToolsDir
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

function Assert-Success {
    param([string]$What)
    if ($LASTEXITCODE -ne 0) { throw "$What failed ($LASTEXITCODE)" }
}

$source = Join-Path $ToolsDir "llama.cpp-$Tag"
$venv = Join-Path $ToolsDir "convert-venv-$Tag"
New-Item -ItemType Directory -Force $ToolsDir | Out-Null

if (-not (Test-Path (Join-Path $source "convert_hf_to_gguf.py"))) {
    $archive = Join-Path $ToolsDir "llama.cpp-$Tag.tar.gz"
    & curl.exe -fL -o $archive "https://github.com/ggml-org/llama.cpp/archive/refs/tags/$Tag.tar.gz"
    Assert-Success "Download"
    & tar.exe -xzf $archive -C $ToolsDir
    Assert-Success "Extract"
}

$python = Join-Path $venv "Scripts/python.exe"
if (-not (Test-Path $python)) {
    & python -m venv $venv
    Assert-Success "Creating the environment"
}
# Keep pip's cache and temporary files beside the environment.
$env:PIP_CACHE_DIR = Join-Path $ToolsDir "pip-cache"
$env:TEMP = $env:TMP = Join-Path $ToolsDir "tmp"
New-Item -ItemType Directory -Force $env:TEMP | Out-Null
& $python -m pip install -r (Join-Path $source "requirements/requirements-convert_hf_to_gguf.txt")
Assert-Success "Installing the converter's requirements"

Write-Host "`nFor settings.local.toml:"
Write-Host "converter = `"$($source -replace '\\', '/')`""
Write-Host "python = `"$($python -replace '\\', '/')`""
