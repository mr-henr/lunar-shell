<#
.SYNOPSIS
  Registers Lunar's sparse package so lunar-ui.exe gets a package identity
  (needed to show other apps' notifications in the dynamic island).

.DESCRIPTION
  Development builds are signed with a local self-signed certificate:
    1. Creates "CN=Lunar Shell Dev" in CurrentUser\My (or reuses it).
    2. Trusts it in LocalMachine\TrustedPeople (needs an elevated prompt).
    3. Packs packaging\ into lunar-identity.msix with MakeAppx and signs it.
    4. Registers the package with the folder of lunar-ui.exe as its
       external location.
  Release builds will ship a package signed with a real certificate.
  Undo everything with -Unregister.

.PARAMETER ExeDir
  Folder that contains lunar-ui.exe. Defaults to the script's ..\ folder
  layout of a release zip, then target\release.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\register-identity.ps1 -ExeDir C:\Lunar
#>
[CmdletBinding()]
param(
  [string]$ExeDir,
  [switch]$Unregister
)
$ErrorActionPreference = 'Stop'
$Subject = 'CN=Lunar Shell Dev'
$PackageName = 'LunarShell'
$Root = Split-Path -Parent $PSScriptRoot

function Test-Admin {
  $id = [Security.Principal.WindowsIdentity]::GetCurrent()
  (New-Object Security.Principal.WindowsPrincipal $id).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

if (-not (Test-Admin)) {
  throw 'Run this script from an elevated PowerShell (Run as administrator).'
}

if ($Unregister) {
  Get-AppxPackage -Name $PackageName | Remove-AppxPackage
  Get-ChildItem Cert:\LocalMachine\TrustedPeople | Where-Object Subject -eq $Subject | Remove-Item
  Get-ChildItem Cert:\CurrentUser\My | Where-Object Subject -eq $Subject | Remove-Item
  Write-Host 'Lunar identity removed.'
  return
}

if (-not $ExeDir) {
  foreach ($candidate in @($Root, (Join-Path $Root 'target\release'))) {
    if (Test-Path (Join-Path $candidate 'lunar-ui.exe')) { $ExeDir = $candidate; break }
  }
}
if (-not $ExeDir -or -not (Test-Path (Join-Path $ExeDir 'lunar-ui.exe'))) {
  throw 'lunar-ui.exe not found. Pass -ExeDir <folder with lunar-ui.exe>.'
}
$ExeDir = (Resolve-Path $ExeDir).Path

# Windows SDK tools.
$kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
$makeappx = Get-ChildItem $kits -Recurse -Filter makeappx.exe -ErrorAction SilentlyContinue |
  Where-Object FullName -like '*x64*' | Sort-Object FullName -Descending | Select-Object -First 1
$signtool = Get-ChildItem $kits -Recurse -Filter signtool.exe -ErrorAction SilentlyContinue |
  Where-Object FullName -like '*x64*' | Sort-Object FullName -Descending | Select-Object -First 1
if (-not $makeappx -or -not $signtool) {
  throw 'MakeAppx/SignTool not found. Install the Windows SDK: winget install Microsoft.WindowsSDK.10.0.26100'
}

# 1-2. Certificate.
$cert = Get-ChildItem Cert:\CurrentUser\My | Where-Object Subject -eq $Subject | Select-Object -First 1
if (-not $cert) {
  $cert = New-SelfSignedCertificate -Type Custom -Subject $Subject -KeyUsage DigitalSignature `
    -FriendlyName 'Lunar Shell development' -CertStoreLocation Cert:\CurrentUser\My `
    -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
}
$cer = Join-Path $env:TEMP 'lunar-dev.cer'
Export-Certificate -Cert $cert -FilePath $cer | Out-Null
if (-not (Get-ChildItem Cert:\LocalMachine\TrustedPeople | Where-Object Thumbprint -eq $cert.Thumbprint)) {
  Import-Certificate -FilePath $cer -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
}

# 3. Pack and sign.
$out = Join-Path $env:TEMP 'lunar-identity.msix'
Remove-Item $out -ErrorAction SilentlyContinue
& $makeappx.FullName pack /d (Join-Path $Root 'packaging') /p $out /nv /o | Out-Null
if ($LASTEXITCODE -ne 0) { throw "MakeAppx failed ($LASTEXITCODE)" }
& $signtool.FullName sign /fd SHA256 /sha1 $cert.Thumbprint /s My $out | Out-Null
if ($LASTEXITCODE -ne 0) { throw "SignTool failed ($LASTEXITCODE)" }

# 4. Register.
Get-AppxPackage -Name $PackageName | Remove-AppxPackage
Add-AppxPackage -Path $out -ExternalLocation $ExeDir
Write-Host "Lunar identity registered for $ExeDir. Restart Lunar, then allow notification access when Windows asks."
