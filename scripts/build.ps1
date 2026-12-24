#!/usr/bin/env pwsh
#Requires -Version 7.6
[CmdletBinding()]
param([string]$Config)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$arguments = @(
    'tauri', 'build', '--ci', '--bundles', 'nsis'
    if ($Config) {
        '--config', (Resolve-Path -LiteralPath $Config).Path
    }
    '--', '--locked'
)
$previous = $env:CARGO_ENCODED_RUSTFLAGS
$previousCl = $env:CL
$previousFlags = $env:CFLAGS_x86_64_pc_windows_msvc
$separator = [char]31
Push-Location -LiteralPath $root
try {
    $metadata = cargo metadata --locked --format-version 1 --no-deps | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Cannot read Cargo metadata.' }
    $paths = [ordered]@{
        user    = $env:USERPROFILE
        cargo   = $env:CARGO_HOME
        rustup  = $env:RUSTUP_HOME
        project = $root
        target  = $metadata.target_directory
    }
    $flags = @(
        if ($previous) {
            $previous.Split($separator)
        } elseif ($env:RUSTFLAGS) {
            $env:RUSTFLAGS.Trim() -split '\s+'
        }
        foreach ($entry in $paths.GetEnumerator()) {
            if ($entry.Value) {
                "--remap-path-prefix=$([IO.Path]::GetFullPath($entry.Value))=/$($entry.Key)"
            }
        }
    )
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join $separator
    $maps = foreach ($entry in $paths.GetEnumerator()) {
        if ($entry.Value) {
            '"/pathmap:{0}=/{1}"' -f [IO.Path]::GetFullPath($entry.Value), $entry.Key
        }
    }
    $env:CL = "$previousCl $($maps -join ' ')".Trim()
    $env:CFLAGS_x86_64_pc_windows_msvc = "$previousFlags /experimental:deterministic".Trim()
    cargo @arguments
    if ($LASTEXITCODE) { throw 'Tauri packaging failed.' }

    $exe = Join-Path $metadata.target_directory 'release/vrctogether.exe'
    $bytes = [IO.File]::ReadAllBytes($exe)
    foreach ($encoding in @([Text.Encoding]::UTF8, [Text.Encoding]::Unicode)) {
        $content = $encoding.GetString($bytes).Replace('/', '\')
        foreach ($path in $paths.Values) {
            if ($path -and $content.Contains([IO.Path]::GetFullPath($path), [StringComparison]::OrdinalIgnoreCase)) {
                throw 'Build paths were found in the binary. Do not distribute it.'
            }
        }
    }
    Write-Output 'Verified that local build directories are absent from the executable.'
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $previous
    $env:CL = $previousCl
    $env:CFLAGS_x86_64_pc_windows_msvc = $previousFlags
    Pop-Location
}

exit 0
