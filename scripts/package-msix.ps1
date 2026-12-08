<#
.SYNOPSIS
  Packs the built Filewinch.exe into an UNSIGNED .msix for the Microsoft Store, in dist\windows\msix\.

.DESCRIPTION
  Produces:
    Filewinch-<version>-windows-x64.msix   for Partner Center only (the Store signs it); never a
                                           release download, so it is never signed here either

  The package holds Filewinch.exe, filewinch.ico, LICENSE and README.md, packaging\windows\msix\Assets\,
  the manifest filled in from packaging\windows\msix\AppxManifest.xml.in, and resources.pri, which
  MakePri.exe builds so Windows picks the scale-, targetsize- and altform-unplated variants of each
  logo. <version> is the workspace version; the package version adds a fourth part of 0 (the Store
  reserves it). scripts/package-msix.sh makes the same package from a Mac or Linux.

  Usage (on Windows, PowerShell 5.1 or later, from anywhere in the repo, after building the exe the
  way package-windows.ps1 does; the release workflow runs it after signing Filewinch.exe):
    $env:MSIX_IDENTITY_NAME = '12345XploreDatum.Filewinch'
    $env:MSIX_PUBLISHER = 'CN=XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX'
    $env:MSIX_PUBLISHER_DISPLAY_NAME = 'XploreDatum Technologies LLP'
    powershell -ExecutionPolicy Bypass -File scripts\package-msix.ps1
  or pass -IdentityName, -Publisher and -PublisherDisplayName (they win over the variables). The
  values are in Partner Center under the app's Product management > Product identity.

  Prerequisites: the Windows 10/11 SDK (MakeAppx.exe and MakePri.exe, found under
  C:\Program Files (x86)\Windows Kits\10\bin\<newest version>\x64), and
  target\x86_64-pc-windows-msvc\release\filewinch.exe already built.

.PARAMETER IdentityName
  Package/Identity/Name (default: $env:MSIX_IDENTITY_NAME).

.PARAMETER Publisher
  Package/Identity/Publisher, the "CN=..." string (default: $env:MSIX_PUBLISHER).

.PARAMETER PublisherDisplayName
  Package/Properties/PublisherDisplayName (default: $env:MSIX_PUBLISHER_DISPLAY_NAME).
#>
[CmdletBinding()]
param(
    [string]$IdentityName = $env:MSIX_IDENTITY_NAME,
    [string]$Publisher = $env:MSIX_PUBLISHER,
    [string]$PublisherDisplayName = $env:MSIX_PUBLISHER_DISPLAY_NAME
)

Set-StrictMode -Version 3.0
$ErrorActionPreference = 'Stop'

# Runs a native command with the arguments given, and throws when it exits non-zero
# (PowerShell 5.1 doesn't). stdout is returned; stderr goes straight to the console. On failure
# stdout is printed before the throw (MakeAppx and MakePri write their errors there).
function Invoke-Native {
    param([Parameter(Mandatory)][string]$Exe, [string[]]$Arguments = @())
    # 'Continue' here so a native program's stderr lines never become terminating errors
    # (PowerShell 5.1 wraps them when output is redirected); the exit code decides.
    $ErrorActionPreference = 'Continue'
    $output = & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) {
        $output | Out-Host
        throw "'$Exe $($Arguments -join ' ')' failed with exit code $LASTEXITCODE."
    }
    $output
}

if ($env:OS -ne 'Windows_NT') {
    throw 'Run this on Windows (scripts/package-msix.sh packs the same MSIX on a Mac or Linux).'
}

# The manifest schema's rules: Name is 3-50 of A-Z a-z 0-9 . - ; Publisher is a distinguished name
# that Partner Center gives as "CN=...".
$Missing = @()
if (-not $IdentityName) { $Missing += 'MSIX_IDENTITY_NAME (-IdentityName)' }
if (-not $Publisher) { $Missing += 'MSIX_PUBLISHER (-Publisher)' }
if (-not $PublisherDisplayName) { $Missing += 'MSIX_PUBLISHER_DISPLAY_NAME (-PublisherDisplayName)' }
if ($Missing.Count -gt 0) {
    throw "Missing $($Missing -join ', '). Copy them from Partner Center > Product management > Product identity."
}
if ($IdentityName -cnotmatch '^[-.A-Za-z0-9]{3,50}$') {
    throw "Identity name '$IdentityName' must be 3-50 characters of A-Z, a-z, 0-9, '.' and '-'."
}
if (-not $Publisher.StartsWith('CN=', [StringComparison]::Ordinal)) {
    throw "Publisher must start with 'CN=' (got '$Publisher')."
}
if ($Publisher.Length -gt 8192) { throw 'Publisher is longer than 8192 characters.' }
if ($PublisherDisplayName.Length -gt 256) { throw 'Publisher display name is longer than 256 characters.' }

# The newest SDK under Windows Kits\10\bin that has both tools.
$KitsBin = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
$SdkBin = Get-ChildItem -LiteralPath $KitsBin -Directory -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -match '^\d+(\.\d+){3}$' } |
    Sort-Object { [version]$_.Name } -Descending |
    ForEach-Object { Join-Path $_.FullName 'x64' } |
    Where-Object {
        (Test-Path -LiteralPath (Join-Path $_ 'makeappx.exe') -PathType Leaf) -and
        (Test-Path -LiteralPath (Join-Path $_ 'makepri.exe') -PathType Leaf)
    } |
    Select-Object -First 1
if (-not $SdkBin) { throw "No Windows SDK with x64 MakeAppx.exe and MakePri.exe under $KitsBin." }
$MakeAppx = Join-Path $SdkBin 'makeappx.exe'
$MakePri = Join-Path $SdkBin 'makepri.exe'
Write-Host "Windows SDK tools: $SdkBin"

$Root = (Resolve-Path (Join-Path $PSScriptRoot '..')).ProviderPath
Push-Location -LiteralPath $Root
try {
    $Metadata = (Invoke-Native cargo @('metadata', '--format-version', '1', '--no-deps')) -join "`n" | ConvertFrom-Json
    $Package = @($Metadata.packages | Where-Object { $_.name -eq 'filewinch-app' })
    if ($Package.Count -ne 1) { throw 'cargo metadata lists no filewinch-app package.' }
    $Version = $Package[0].version
    $TargetDir = $Metadata.target_directory
    if (-not $env:CARGO_TARGET_DIR -and -not (Test-Path -LiteralPath (Split-Path -Parent $TargetDir))) {
        $TargetDir = Join-Path $Root 'target'
    }
    if ($Version -notmatch '^(\d+)\.(\d+)\.(\d+)$') { throw "Version '$Version' isn't x.y.z, which MSIX needs." }
    foreach ($Part in $Matches[1..3]) {
        if ([int]$Part -gt 65535) { throw "Version '$Version': each part must be at most 65535." }
    }
    $Version4 = "$Version.0"

    $Exe = Join-Path $TargetDir 'x86_64-pc-windows-msvc\release\filewinch.exe'
    if (-not (Test-Path -LiteralPath $Exe -PathType Leaf)) {
        throw "$Exe doesn't exist. Build it first: cargo build --release --locked -p filewinch-app --target x86_64-pc-windows-msvc --no-default-features --features backends"
    }
    $Template = Join-Path $Root 'packaging\windows\msix\AppxManifest.xml.in'
    $Assets = Join-Path $Root 'packaging\windows\msix\Assets'
    if (-not (Test-Path -LiteralPath $Template -PathType Leaf)) { throw "$Template is missing." }
    if (-not (Test-Path -LiteralPath $Assets -PathType Container)) { throw "$Assets is missing (assets/icon/render-msix.sh renders it)." }

    $Out = Join-Path $Root 'dist\windows\msix'
    $Name = "Filewinch-$Version-windows-x64"
    # Outside the layout: the PRI config must not end up in the package.
    $Build = Join-Path $Out ".$Name.building"
    $Layout = Join-Path $Build 'layout'
    if (Test-Path -LiteralPath $Build) { Remove-Item -LiteralPath $Build -Recurse -Force }
    New-Item -ItemType Directory -Force -Path (Join-Path $Layout 'Assets') | Out-Null
    try {
        # --- manifest ----------------------------------------------------------------------------
        $Manifest = [IO.File]::ReadAllText($Template)
        $Fill = [ordered]@{
            '@IDENTITY_NAME@'          = [Security.SecurityElement]::Escape($IdentityName)
            '@PUBLISHER@'              = [Security.SecurityElement]::Escape($Publisher)
            '@PUBLISHER_DISPLAY_NAME@' = [Security.SecurityElement]::Escape($PublisherDisplayName)
            '@VERSION@'                = $Version4
        }
        foreach ($Key in $Fill.Keys) { $Manifest = $Manifest.Replace($Key, $Fill[$Key]) }
        if ($Manifest -cmatch '@[A-Z_]+@') { throw "The manifest still has a placeholder ($($Matches[0])) after filling it in." }
        try { [xml]$Manifest | Out-Null } catch { throw "The filled-in manifest isn't well-formed XML: $($_.Exception.Message)" }
        $ManifestPath = Join-Path $Layout 'AppxManifest.xml'
        [IO.File]::WriteAllText($ManifestPath, $Manifest, (New-Object Text.UTF8Encoding $false))

        # --- files -------------------------------------------------------------------------------
        Copy-Item -LiteralPath $Exe -Destination (Join-Path $Layout 'Filewinch.exe')
        Copy-Item -LiteralPath (Join-Path $Root 'assets\icon\filewinch.ico') -Destination $Layout
        foreach ($Doc in @('LICENSE', 'README.md')) {
            Copy-Item -LiteralPath (Join-Path $Root $Doc) -Destination $Layout
        }
        Copy-Item -Path (Join-Path $Assets '*.png') -Destination (Join-Path $Layout 'Assets')

        # --- resources.pri -----------------------------------------------------------------------
        # One package, not a bundle: drop the config's <packaging> section, which would otherwise
        # split the scale variants into resource-pack PRI files this package doesn't have.
        $PriConfig = Join-Path $Build 'priconfig.xml'
        Invoke-Native $MakePri @('createconfig', '/cf', $PriConfig, '/dq', 'en-US', '/pv', '10.0.0', '/o') | Out-Host
        [xml]$Config = [IO.File]::ReadAllText($PriConfig)
        foreach ($Node in @($Config.SelectNodes('/resources/packaging'))) { [void]$Node.ParentNode.RemoveChild($Node) }
        $Config.Save($PriConfig)
        Invoke-Native $MakePri @('new', '/pr', $Layout, '/cf', $PriConfig, '/mn', $ManifestPath,
            '/of', (Join-Path $Layout 'resources.pri'), '/o') | Out-Host

        # --- pack (unsigned: Partner Center signs it) --------------------------------------------
        New-Item -ItemType Directory -Force -Path $Out | Out-Null
        $Building = Join-Path $Build "$Name.msix"
        Invoke-Native $MakeAppx @('pack', '/d', $Layout, '/p', $Building, '/o') | Out-Host
        if (-not (Test-Path -LiteralPath $Building -PathType Leaf)) { throw "MakeAppx finished but $Building is missing." }
        $Msix = Join-Path $Out "$Name.msix"
        Move-Item -LiteralPath $Building -Destination $Msix -Force
        Write-Host "wrote $Msix (unsigned; upload it to Partner Center, which signs it)"
    } finally {
        if (Test-Path -LiteralPath $Build) { Remove-Item -LiteralPath $Build -Recurse -Force }
    }
} finally {
    Pop-Location
}
