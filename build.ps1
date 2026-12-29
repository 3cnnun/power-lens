#requires -Version 5.1
<#
Build Power Lens (Rust + WinUI 3), stage a runnable folder under dist\,
and package a GitHub Release zip (with SHA256 checksum).
Requirements: Rust stable (MSVC toolchain) and Windows SDK 10 (rc.exe).
#>
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Push-Location $root
try {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        $fallbackCargo = Join-Path $env:LOCALAPPDATA 'PowerLensBuild\cargo\bin'
        $fallbackRust = Join-Path $env:LOCALAPPDATA 'PowerLensBuild\rustup\toolchains\stable-x86_64-pc-windows-msvc\bin'
        if (Test-Path (Join-Path $fallbackCargo 'cargo.exe')) {
            $env:CARGO_HOME = Join-Path $env:LOCALAPPDATA 'PowerLensBuild\cargo'
            $env:RUSTUP_HOME = Join-Path $env:LOCALAPPDATA 'PowerLensBuild\rustup'
            $env:PATH = "$fallbackCargo;$fallbackRust;$env:PATH"
        } else {
            throw 'cargo not found. Install Rust stable with the x86_64-pc-windows-msvc toolchain first.'
        }
    }

    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }

    $version = (Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
    $dist = Join-Path $root 'dist'
    New-Item -ItemType Directory -Path $dist -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $root 'target\release\PowerLens.exe') -Destination (Join-Path $dist 'PowerLens.exe') -Force
    $assets = Join-Path $dist 'Assets'
    New-Item -ItemType Directory -Path $assets -Force | Out-Null
    Copy-Item -Path (Join-Path $root 'Assets\*') -Destination $assets -Force

    # Stage clean release archive for GitHub Releases
    $stage = Join-Path $dist "stage-$version"
    if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
    New-Item -ItemType Directory -Path (Join-Path $stage 'Assets') -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $dist 'PowerLens.exe') -Destination (Join-Path $stage 'PowerLens.exe') -Force
    Copy-Item -Path (Join-Path $root 'Assets\*') -Destination (Join-Path $stage 'Assets') -Force
    Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination (Join-Path $stage 'LICENSE') -Force

    $zipPath = Join-Path $dist "PowerLens-$version-win-x64.zip"
    if (Test-Path $zipPath) { Remove-Item -Force $zipPath }
    Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zipPath -CompressionLevel Optimal
    Remove-Item -Recurse -Force $stage

    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $zipPath).Hash
    Set-Content -LiteralPath "$zipPath.sha256" -Value "$hash  $(Split-Path -Leaf $zipPath)" -Encoding Ascii

    Write-Host "Ready: $(Join-Path $dist 'PowerLens.exe')"
    Write-Host "Release ZIP: $zipPath"
    Write-Host "SHA256: $hash"
} finally {
    Pop-Location
}
