# Inferix - Windows launch script.
#
# Phase 6+: Inferix is a process manager + API proxy.
# It spawns llama-server as a subprocess (Vulkan build for Intel Arc B70).
# No GPU feature flags are needed at the Rust level; GPU is handled by llama-server.
#
# The llama-server path and GPU selection come from config.toml.

# Prevent WDDM VRAM fragmentation on NVIDIA when llama-server uses CUDA internally.
$env:LLAMA_CUDA_NO_GRAPHS = "1"

Write-Host "Starting Inferix (proxy mode - llama-server backend)" -ForegroundColor Cyan

# No feature flags required: GPU backend is inside llama-server, not this process.
cargo run --release -- serve
