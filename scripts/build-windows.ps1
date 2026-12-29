#Requires -Version 5.1
[CmdletBinding()]
param(
    [string]$SyncUrl = $env:NEXO_SYNC_URL,
    [switch]$UseInstalledPackages
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$destination = Join-Path $root 'build\releases'
$previous = $env:VITE_NEXO_SYNC_URL
if ($env:NEXO_TEST_PROFILE) { throw 'Unset NEXO_TEST_PROFILE before packaging a release.' }
if ($SyncUrl -and $SyncUrl -notmatch '^https://[a-zA-Z0-9.-]+(:[0-9]+)?/?$') {
    throw 'NEXO_SYNC_URL must be an HTTPS origin, without path, query or user info.'
}

Push-Location (Join-Path $root 'windows')
try {
    $env:VITE_NEXO_SYNC_URL = $SyncUrl
    $version = (Get-Content -LiteralPath 'package.json' -Raw | ConvertFrom-Json).version
    $target = (& rustc -vV | Select-String '^host: ').Line
    if ($LASTEXITCODE -ne 0 -or $target -notmatch 'x86_64-pc-windows-') {
        throw 'This package requires a Windows x64 Rust toolchain.'
    }
    if (-not $UseInstalledPackages) {
        & npm.cmd ci --no-audit --no-fund
        if ($LASTEXITCODE) { throw 'npm ci failed' }
    }
    & npm.cmd test
    if ($LASTEXITCODE) { throw 'React tests failed' }
    & .\node_modules\.bin\tauri.cmd build --ci --bundles nsis -- --locked
    if ($LASTEXITCODE) { throw 'Tauri build failed' }

    $release = Join-Path $PWD 'src-tauri\target\release'
    $installer = Join-Path $release "bundle\nsis\Nexo_$($version)_x64-setup.exe"
    New-Item -ItemType Directory -Path $destination -Force | Out-Null
    $name = Join-Path $destination "Nexo-$version-Windows-x64"
    Copy-Item -LiteralPath $installer -Destination "$name-Setup.exe" -Force
    $files = @(Join-Path $release 'nexo.exe')
    $loader = Join-Path $release 'WebView2Loader.dll'
    if (Test-Path -LiteralPath $loader) { $files += $loader }
    elseif ($target -match '-gnu') { throw 'Missing WebView2Loader.dll for the standalone app' }
    Compress-Archive -LiteralPath $files -DestinationPath "$name.zip" -Force
    Get-FileHash -LiteralPath "$name-Setup.exe", "$name.zip" -Algorithm SHA256
} finally {
    $env:VITE_NEXO_SYNC_URL = $previous
    Pop-Location
}
