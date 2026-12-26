# Writes the winget manifests for a published release, ready to send to github.com/microsoft/winget-pkgs.
#   powershell -ExecutionPolicy Bypass -File packaging\winget.ps1 -Version 2.0.0
param([Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version, [string]$Sha256)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$id = 'KumarRoushan9234.VitalsHWBar'
$home_page = 'https://github.com/KumarRoushan9234/Vitals'
$url = "$home_page/releases/download/v$Version/VitalsRustSetup.exe"
if (-not $Sha256) {
    $sums = [Text.Encoding]::ASCII.GetString((Invoke-WebRequest "$home_page/releases/download/v$Version/SHA256SUMS" -UseBasicParsing).Content)
    if ($sums -notmatch '(?m)^([0-9a-fA-F]{64})\s+\*?VitalsRustSetup\.exe\s*$') { throw 'No fingerprint for VitalsRustSetup.exe in this release.' }
    $Sha256 = $Matches[1]
}
$folder = Join-Path $PSScriptRoot "..\dist\winget\manifests\k\KumarRoushan9234\VitalsHWBar\$Version"
New-Item -ItemType Directory -Force $folder | Out-Null
$common = "PackageIdentifier: $id`nPackageVersion: $Version`n"
$end = "ManifestVersion: 1.6.0`n"

function Write-Manifest($Name, $Kind, $Body) {
    $schema = "# yaml-language-server: `$schema=https://aka.ms/winget-manifest.$Kind.1.6.0.schema.json`n"
    [IO.File]::WriteAllText((Join-Path (Resolve-Path $folder) $Name), $schema + $common + $Body + "ManifestType: $Kind`n" + $end)
}

Write-Manifest "$id.yaml" 'version' "DefaultLocale: en-US`n"
Write-Manifest "$id.installer.yaml" 'installer' @"
InstallerType: exe
Scope: user
InstallModes:
- interactive
- silent
InstallerSwitches:
  Silent: /silent
  SilentWithProgress: /silent
UpgradeBehavior: install
AppsAndFeaturesEntries:
- DisplayName: Vitals HWBar
  Publisher: KumarRoushan9234
  ProductCode: VitalsHwbar
Installers:
- Architecture: x64
  InstallerUrl: $url
  InstallerSha256: $($Sha256.ToUpper())

"@.Replace("`r`n", "`n")
Write-Manifest "$id.locale.en-US.yaml" 'defaultLocale' @"
PackageLocale: en-US
Publisher: KumarRoushan9234
PublisherUrl: https://github.com/KumarRoushan9234
PublisherSupportUrl: $home_page/issues
PackageName: Vitals HWBar
PackageUrl: https://kumarroushan9234.github.io/Vitals/
License: MIT
LicenseUrl: $home_page/blob/main/LICENSE
ShortDescription: A tiny always-on-top widget for CPU, GPU, RAM, network, disk and battery.
Moniker: vitals-hwbar
Tags:
- cpu
- gpu
- hardware-monitor
- ram
- system-monitor
- widget

"@.Replace("`r`n", "`n")
Write-Host "Written to $((Resolve-Path $folder).Path)"
