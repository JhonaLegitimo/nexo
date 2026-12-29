#Requires -Version 5.1
# Build a source archive on Windows. AppKit itself must be compiled on macOS.
[CmdletBinding()]
param([string]$SyncUrl = $env:NEXO_SYNC_URL)
$ErrorActionPreference = 'Stop'
if ($SyncUrl -and $SyncUrl -notmatch '^https://[a-zA-Z0-9.-]+(:[0-9]+)?/?$') {
    throw 'NEXO_SYNC_URL must be an HTTPS origin.'
}
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$root = Split-Path -Parent $PSScriptRoot
$destination = Join-Path $root 'build\releases'
New-Item -ItemType Directory -Path $destination -Force | Out-Null
$version = (Get-Content -LiteralPath (Join-Path $root 'windows\package.json') -Raw | ConvertFrom-Json).version
$archiveRoot = "Nexo-$version-Mac"
$path = Join-Path $destination "$archiveRoot-fuentes.zip"
$utf8 = New-Object System.Text.UTF8Encoding($false)

function Add-NexoSource {
    param([string]$Name, [string]$Text)
    $entry = $archive.CreateEntry("$archiveRoot/$Name")
    if ($Name -match '\.(sh|command)$') { $entry.ExternalAttributes = 0x81ED0000 }
    else { $entry.ExternalAttributes = 0x81A40000 }
    $bytes = $utf8.GetBytes(($Text -replace "\r\n?", "`n"))
    $stream = $entry.Open()
    try { $stream.Write($bytes, 0, $bytes.Length) }
    finally { $stream.Dispose() }
}

Push-Location $root
try {
    $sources = & git -c core.quotepath=false ls-files --cached --others --exclude-standard -- core macos uniffi-bindgen
    if ($LASTEXITCODE) { throw 'Could not list project sources' }
    $sources = @($sources | Where-Object { $_ -match '\.(rs|toml|swift|plist)$' })
    $sources += @('Cargo.toml', 'Cargo.lock', 'README.md', 'scripts/build.sh', 'scripts/install.sh', 'scripts/make-icon.swift')
    if (Test-Path -LiteralPath 'docs/sincronizacion.md') { $sources += 'docs/sincronizacion.md' }
    $installer = @'
#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
export NEXO_SYNC_URL='SYNC_ORIGIN'
if ! command -v cargo >/dev/null; then
    echo "Necesitas Rust con Cargo. Visita https://rustup.rs/ y vuelve a abrir este archivo."
    exit 1
fi
if ! xcrun --find swiftc >/dev/null; then
    echo "Instala las herramientas de Apple con xcode-select --install y vuelve a intentarlo."
    exit 1
fi
bash scripts/build.sh
bash scripts/install.sh
'@
    $temp = Join-Path $destination ([IO.Path]::GetRandomFileName())
    $archive = [IO.Compression.ZipFile]::Open($temp, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($file in $sources) {
            $full = Join-Path $root $file
            Add-NexoSource -Name $file -Text ([IO.File]::ReadAllText($full, $utf8))
        }
        Add-NexoSource -Name 'Instalar Nexo.command' -Text ($installer.Replace('SYNC_ORIGIN', $SyncUrl))
    } finally { $archive.Dispose() }
    # ZipArchive on Windows stores the mode bits but tags the entries as DOS.
    # Mark their originating system as Unix so Finder honors executable bits.
    $zip = [IO.File]::ReadAllBytes($temp)
    $end = $zip.Length - 22
    if ([BitConverter]::ToUInt32($zip, $end) -ne 0x06054b50) { throw 'Missing ZIP directory' }
    $position = [BitConverter]::ToUInt32($zip, $end + 16)
    $entries = [BitConverter]::ToUInt16($zip, $end + 10)
    for ($entryNo = 0; $entryNo -lt $entries; $entryNo++) {
        if ([BitConverter]::ToUInt32($zip, $position) -ne 0x02014b50) { throw 'Invalid ZIP entry' }
        $zip[$position + 5] = 3
        $position += 46 + [BitConverter]::ToUInt16($zip, $position + 28) +
            [BitConverter]::ToUInt16($zip, $position + 30) + [BitConverter]::ToUInt16($zip, $position + 32)
    }
    [IO.File]::WriteAllBytes($temp, $zip)
    Move-Item -LiteralPath $temp -Destination $path -Force
    Get-FileHash -LiteralPath $path -Algorithm SHA256
} finally { Pop-Location }
