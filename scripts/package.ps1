#!/usr/bin/env pwsh
#Requires -Version 7.6
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidatePattern('\A[A-Za-z0-9][A-Za-z0-9-]{0,38}/(?!\.{1,2}\z)[A-Za-z0-9_.-]{1,100}\z')]
    [string]$Repository,
    [string]$PublicKey = '',
    [string]$Version = '',
    [string]$DistRoot = '',
    [switch]$AllowUnsigned
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Resolve-ReleaseVersion {
    [CmdletBinding()]
    [OutputType([hashtable])]
    param([Parameter(Mandatory)][string]$RawVersion)

    $cleaned = $RawVersion.Trim() -replace '^[vV]', ''
    if ($cleaned -cmatch '\A(\d{4})\.(\d{1,2})\.(\d{1,2})\.(\d+)(-[A-Za-z0-9][A-Za-z0-9.-]*)?\z') {
        $year = [int]$Matches[1]
        $month = [int]$Matches[2]
        $day = [int]$Matches[3]
        $revision = [int]$Matches[4]
        $suffix = if ($Matches.ContainsKey(5) -and $Matches[5]) { $Matches[5] } else { '' }
        if ($year -lt 2020 -or $month -lt 1 -or $month -gt 12 -or $day -lt 1 -or $day -gt 31) {
            throw "Invalid calendar version: $cleaned"
        }
        $minor = ($month * 100) + $day
        return @{
            Tag          = $cleaned
            SemVer       = "$year.$minor.$revision$suffix"
            IsPrerelease = [bool]$suffix
        }
    }
    if ($cleaned -cmatch '\A\d+\.\d+\.\d+(-[A-Za-z0-9][A-Za-z0-9.-]*)?\z') {
        return @{
            Tag          = $cleaned
            SemVer       = $cleaned
            IsPrerelease = $cleaned.Contains('-')
        }
    }
    throw "Version must be YYYY.M.D.N(-beta) or X.Y.Z(-beta), got '$cleaned'."
}

function Read-UpdaterPublicKey {
    [CmdletBinding()]
    [OutputType([string])]
    param(
        [string]$Path,
        [string]$EnvValue
    )

    $raw = ''
    if (-not [string]::IsNullOrWhiteSpace($Path)) {
        $resolved = (Resolve-Path -LiteralPath $Path).Path
        $raw = [IO.File]::ReadAllText($resolved).Trim()
    } elseif (-not [string]::IsNullOrWhiteSpace($EnvValue)) {
        $raw = $EnvValue.Trim()
    } else {
        return ''
    }
    try {
        $decoded = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($raw))
    } catch [FormatException] {
        throw 'Use the .pub file created by cargo tauri signer generate.'
    }
    if ($decoded -cnotmatch '\Auntrusted comment: minisign public key:? [^\r\n]*\r?\nRW[A-Za-z0-9+/]{54}\s*\z') {
        throw 'Unexpected public key format.'
    }
    return $raw
}

$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$dist = if ([string]::IsNullOrWhiteSpace($DistRoot)) {
    Join-Path $root 'dist'
} else {
    $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($DistRoot)
}
$stage = Join-Path $dist ('.package-' + [Guid]::NewGuid().ToString('N'))
$overlay = Join-Path $stage 'release.json'
$encoding = [Text.UTF8Encoding]::new($false)
$feed = "https://github.com/$Repository/releases/latest/download/latest.json"

Push-Location -LiteralPath $root
$previousVersion = $env:VRC_TOGETHER_VERSION
$previousContact = $env:VRC_TOGETHER_CONTACT
try {
    $metadata = cargo metadata --locked --format-version 1 --no-deps | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Cannot read Cargo metadata.' }
    $rawVersion = if ([string]::IsNullOrWhiteSpace($Version)) {
        $metadata.packages[0].version
    } else {
        $Version
    }
    $resolved = Resolve-ReleaseVersion -RawVersion $rawVersion
    $tagVersion = $resolved.Tag
    $semver = $resolved.SemVer
    $isPrerelease = $resolved.IsPrerelease

    $hasPrivateKey = -not [string]::IsNullOrWhiteSpace($env:TAURI_SIGNING_PRIVATE_KEY)
    $public = Read-UpdaterPublicKey -Path $PublicKey -EnvValue ($env:TAURI_SIGNING_PUBLIC_KEY ?? '')
    $isSigned = $hasPrivateKey -and -not [string]::IsNullOrWhiteSpace($public)
    if (-not $isSigned) {
        if (-not ($AllowUnsigned -and $isPrerelease)) {
            throw 'Set TAURI_SIGNING_PRIVATE_KEY and pass -PublicKey (or TAURI_SIGNING_PUBLIC_KEY) for signed releases.'
        }
    }

    $output = Join-Path $dist "v$tagVersion"
    if (Test-Path -LiteralPath $output) { throw "A package already exists at $output." }
    $null = New-Item -ItemType Directory -Path $stage -Force

    $config = @{ version = $semver }
    if ($isSigned) {
        $config.bundle = @{ createUpdaterArtifacts = $true }
        $config.plugins = @{ updater = @{ pubkey = $public; endpoints = @($feed); requireSignedVersion = $true } }
    }
    [IO.File]::WriteAllText($overlay, ($config | ConvertTo-Json -Depth 6), $encoding)

    $env:VRC_TOGETHER_VERSION = $tagVersion
    if (-not $isSigned) {
        $env:VRC_TOGETHER_CONTACT = "https://github.com/$Repository"
    }

    $start = [DateTime]::UtcNow.AddSeconds(-1)
    & (Join-Path $PSScriptRoot 'build.ps1') -Config $overlay
    if ($LASTEXITCODE) { throw 'Build failed.' }

    $installer = Join-Path $metadata.target_directory "release/bundle/nsis/VRC Together_$($semver)_x64-setup.exe"
    $name = "VrcTogether-$tagVersion-x64-setup.exe"
    $suffixes = if ($isSigned) { @('', '.sig') } else { @('') }
    foreach ($suffix in $suffixes) {
        $artifact = Get-Item -LiteralPath ($installer + $suffix)
        if ($artifact.LastWriteTimeUtc -lt $start -or $artifact.Length -eq 0) {
            throw 'Missing or stale installer artifact.'
        }
        Copy-Item -LiteralPath $artifact.FullName -Destination (Join-Path $stage ($name + $suffix))
    }

    $checksumFiles = [System.Collections.Generic.List[string]]::new()
    $checksumFiles.Add($name)
    if ($isSigned) {
        $checksumFiles.Add("$name.sig")
        if (-not $isPrerelease) {
            $keyPath = Join-Path $stage 'release.pub'
            [IO.File]::WriteAllText($keyPath, $public, $encoding)
            try {
                cargo run --quiet --locked --example manifest -- $feed $keyPath $stage $semver $tagVersion
                if ($LASTEXITCODE) { throw 'Release verification failed.' }
            } finally {
                Remove-Item -LiteralPath $keyPath -ErrorAction SilentlyContinue
            }
            $checksumFiles.Add('latest.json')
        }
    }

    $lines = foreach ($file in $checksumFiles) {
        $hash = Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $stage $file)
        $hash.Hash.ToLowerInvariant() + '  ' + $file
    }
    [IO.File]::WriteAllLines((Join-Path $stage 'SHA256SUMS'), [string[]]$lines, $encoding)
    Remove-Item -LiteralPath $overlay
    [IO.Directory]::Move($stage, $output)
    Write-Output "Verified release files in $output"
} finally {
    $env:VRC_TOGETHER_VERSION = $previousVersion
    $env:VRC_TOGETHER_CONTACT = $previousContact
    Pop-Location
    $stageParent = [IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($stage))
    if ((Test-Path -LiteralPath $stage) -and ($stageParent -eq [IO.Path]::GetFullPath($dist))) {
        Remove-Item -LiteralPath $stage -Recurse -Force
    }
}

exit 0
