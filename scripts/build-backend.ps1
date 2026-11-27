# build-backend.ps1 — Build the llama-server Vulkan backend used by Inferix.
#
# Produces:
#   <OutputDir>/llama-server-vulkan.exe — ggml-org/llama.cpp, Vulkan
#
# Prerequisites:
#   - CMake 3.20+      : cmake --version
#   - Visual Studio Build Tools 2022 (MSVC v143)
#   - Vulkan SDK       : vulkaninfo
#   - Git              : git --version
#
# Usage:
#   .\scripts\build-backend.ps1
#   .\scripts\build-backend.ps1 -OutputDir C:/llama

param(
    [string]$OutputDir = "C:/llama",

    [string]$BuildDir = "$env:TEMP/inferix-builds"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

# ── Helpers ───────────────────────────────────────────────────────────────────

function Write-Step { param([string]$Msg) Write-Host "`n==> $Msg" -ForegroundColor Cyan }
function Write-Ok   { param([string]$Msg) Write-Host "    OK: $Msg" -ForegroundColor Green }
function Write-Fail { param([string]$Msg) Write-Host "    FAIL: $Msg" -ForegroundColor Red; exit 1 }

function Assert-Command {
    param([string]$Name, [string]$Hint)
    if (-not (Get-Command $Name -ErrorAction SilentlyContinue)) {
        Write-Fail "$Name not found. $Hint"
    }
    Write-Ok "$Name available"
}

# ── Preflight checks ──────────────────────────────────────────────────────────

Write-Step "Checking prerequisites"
Assert-Command "git"    "Install Git from https://git-scm.com"
Assert-Command "cmake"  "Install CMake 3.20+ and add to PATH"
Assert-Command "ninja"  "Install Ninja: winget install Ninja-build.Ninja"

if (-not (Get-Command "vulkaninfo" -ErrorAction SilentlyContinue)) {
    Write-Host "    WARN: vulkaninfo not found - install Vulkan SDK for Vulkan GPU support" -ForegroundColor Yellow
} else {
    Write-Ok "Vulkan SDK present"
}

if (-not (Test-Path $OutputDir)) {
    New-Item -ItemType Directory -Path $OutputDir -Force | Out-Null
}
if (-not (Test-Path $BuildDir)) {
    New-Item -ItemType Directory -Path $BuildDir -Force | Out-Null
}

# ── Build: llama-server (Vulkan) ──────────────────────────────────────────────

function Build-VulkanServer {
    Write-Step "Building llama-server (Vulkan build) from ggml-org/llama.cpp"

    $srcDir = "$BuildDir/llama-cpp-vulkan"
    $bldDir = "$srcDir/build-vulkan"

    if (-not (Test-Path $srcDir)) {
        Write-Host "    Cloning ggml-org/llama.cpp..."
        git clone --depth 1 https://github.com/ggml-org/llama.cpp.git $srcDir
    } else {
        Write-Host "    Updating existing clone..."
        git -C $srcDir pull --ff-only
    }

    New-Item -ItemType Directory -Path $bldDir -Force | Out-Null

    Write-Host "    Running CMake configure..."
    cmake -S $srcDir -B $bldDir `
        -G Ninja `
        -DCMAKE_BUILD_TYPE=Release `
        -DGGML_VULKAN=ON `
        -DGGML_CUDA=OFF `
        -DLLAMA_BUILD_SERVER=ON `
        -DLLAMA_BUILD_TESTS=OFF `
        -DLLAMA_BUILD_EXAMPLES=OFF

    Write-Host "    Building (this takes several minutes)..."
    cmake --build $bldDir --config Release --target llama-server -j

    $exe = "$bldDir/bin/llama-server.exe"
    if (-not (Test-Path $exe)) {
        # Some cmake configs place the binary at $bldDir/llama-server.exe
        $exe = "$bldDir/llama-server.exe"
    }
    if (-not (Test-Path $exe)) {
        Write-Fail "llama-server.exe not found after build. Check build output above."
    }

    $dest = "$OutputDir/llama-server-vulkan.exe"
    Copy-Item $exe $dest -Force

    # Copy required DLLs (ggml-vulkan.dll etc.) to the output dir.
    $dllSrc = Split-Path $exe
    Get-ChildItem "$dllSrc/*.dll" -ErrorAction SilentlyContinue | ForEach-Object {
        Copy-Item $_.FullName $OutputDir -Force
        Write-Host "    Copied: $($_.Name)"
    }

    Write-Ok "llama-server-vulkan.exe -> $dest"
}

# ── Main ──────────────────────────────────────────────────────────────────────

Write-Step "Inferix backend build"

Build-VulkanServer

Write-Step "Build complete"
Write-Host ""
Write-Host "Output binary:" -ForegroundColor White
Write-Host "  $OutputDir/llama-server-vulkan.exe"
Write-Host ""
Write-Host "Update config.toml [backend] binary_path to point at this binary." -ForegroundColor Yellow
