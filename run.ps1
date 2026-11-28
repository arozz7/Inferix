# Inferix - Windows launch script.
#
# Builds the current code if needed, then starts the API server (port 7432 by
# default). Inferix starts llama-server itself: its path, the model and the GPUs
# come from the config file.
#
#   .\run.ps1                          # uses config.toml
#   .\run.ps1 -Config other.toml       # another configuration
#   .\run.ps1 --port 7500              # extra options for `serve`
#
# Only one Inferix can run at a time. Stop it with Ctrl+C.
[CmdletBinding(PositionalBinding = $false)]
param(
    # Relative paths start at the project folder.
    [string]$Config = "config.toml",

    [Parameter(ValueFromRemainingArguments = $true)]
    # Empty, not null: splatting null would pass an empty argument.
    [string[]]$ServeArgs = @()
)

# Run from the project folder, wherever the script was called from.
Push-Location $PSScriptRoot
try {
    # Without this, Inferix would start with built-in defaults.
    if (-not (Test-Path $Config)) {
        Write-Host "Config file '$Config' not found. To start from the example:" -ForegroundColor Red
        Write-Host "  Copy-Item config.example.toml config.toml"
        exit 1
    }

    # Prevent WDDM VRAM fragmentation on NVIDIA when llama-server uses CUDA internally.
    $env:LLAMA_CUDA_NO_GRAPHS = "1"

    Write-Host "Starting Inferix with $Config" -ForegroundColor Cyan

    # No feature flags required: the GPU backend is inside llama-server.
    cargo run --release -- --config $Config serve @ServeArgs
    exit $LASTEXITCODE
}
finally {
    Pop-Location
}
