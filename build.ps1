#requires -Version 5.1
<#
Build Power Lens (Rust + WinUI 3) and stage a runnable folder under dist\.
Requirements: Rust stable (MSVC toolchain) and Windows SDK 10 (rc.exe).
#>
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Push-Location $root
try {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        throw 'cargo not found. Install Rust stable with the x86_64-pc-windows-msvc toolchain first.'
    }
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }

    $dist = Join-Path $root 'dist'
    New-Item -ItemType Directory -Path $dist -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $root 'target\release\PowerLens.exe') -Destination (Join-Path $dist 'PowerLens.exe') -Force
    $assets = Join-Path $dist 'Assets'
    New-Item -ItemType Directory -Path $assets -Force | Out-Null
    Copy-Item -Path (Join-Path $root 'Assets\*') -Destination $assets -Force
    Write-Host "Ready: $(Join-Path $dist 'PowerLens.exe')"
} finally {
    Pop-Location
}
