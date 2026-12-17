# Builds the per-user Windows installer from a folder that holds the program.
#   pwsh tools/release/build-installer.ps1 -Flavor basic -Source dist/globe-dashboard -Out dist/installer
# Uses Inno Setup (free, open source). If the runner has no Inno Setup, it is
# installed with Chocolatey first (CI machines only). Writes
#   <Out>/globe-dashboard[-full]-<version>-windows-x64-setup.exe
# and prints its SHA-256.
param(
  [Parameter(Mandatory)][ValidateSet("basic", "full")][string]$Flavor,
  [Parameter(Mandatory)][string]$Source,
  [Parameter(Mandatory)][string]$Out,
  # Defaults to the version in the workspace Cargo.toml.
  [string]$Version = ""
)
$ErrorActionPreference = "Stop"
$root = (Resolve-Path (Join-Path $PSScriptRoot "../..")).Path

if (-not $Version) {
  $m = Select-String -Path (Join-Path $root "Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
  if (-not $m) { throw "No version in Cargo.toml" }
  $Version = $m.Matches[0].Groups[1].Value
}
# Windows' own file version takes numbers only: 0.3.0-rc.1 -> 0.3.0
$num = ($Version -split '[-+]')[0]
$repo = if ($env:GITHUB_REPOSITORY) { $env:GITHUB_REPOSITORY } else { "Yuno550/globe-dashboard" }

function Find-Iscc {
  $cmd = Get-Command iscc.exe -ErrorAction SilentlyContinue
  if ($cmd) { return $cmd.Source }
  $places = @()
  foreach ($base in @(${env:ProgramFiles(x86)}, $env:ProgramFiles, (Join-Path $env:LOCALAPPDATA "Programs"))) {
    if (-not $base) { continue }
    foreach ($v in @("Inno Setup 7", "Inno Setup 6")) { $places += (Join-Path $base "$v\ISCC.exe") }
  }
  foreach ($p in $places) { if (Test-Path $p) { return $p } }
  return $null
}

$iscc = Find-Iscc
if (-not $iscc) {
  Write-Host "Inno Setup not found; installing it with Chocolatey"
  choco install innosetup -y --no-progress | Out-Host
  $iscc = Find-Iscc
}
if (-not $iscc) { throw "Inno Setup's compiler (ISCC.exe) was not found" }
Write-Host "Inno Setup: $iscc"

$src = (Resolve-Path $Source).Path
if (-not (Test-Path (Join-Path $src "globe-dashboard.exe"))) { throw "$src has no globe-dashboard.exe" }
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$outDir = (Resolve-Path $Out).Path
$work = Join-Path ([System.IO.Path]::GetTempPath()) "gd-installer-$Flavor"
New-Item -ItemType Directory -Force -Path $work | Out-Null
$icon = Join-Path $work "app.ico"
$py = if (Get-Command python -ErrorAction SilentlyContinue) { "python" } else { "py" }
& $py -I (Join-Path $root "tools/release/make_icon.py") $icon
if ($LASTEXITCODE -ne 0) { throw "make_icon.py failed" }

& $iscc /Qp "/DFlavor=$Flavor" "/DAppVersion=$Version" "/DNumVersion=$num" "/DSourceDir=$src" `
  "/DOutputDir=$outDir" "/DIconFile=$icon" "/DRepo=$repo" (Join-Path $root "tools/release/installer.iss")
if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed ($LASTEXITCODE)" }

$name = if ($Flavor -eq "full") { "globe-dashboard-full-$Version-windows-x64-setup.exe" } else { "globe-dashboard-$Version-windows-x64-setup.exe" }
$setup = Join-Path $outDir $name
if (-not (Test-Path $setup)) { throw "expected $setup" }
$h = (Get-FileHash -Algorithm SHA256 $setup).Hash.ToLower()
Write-Host ("{0}  {1}  ({2:N1} MB)" -f $h, $name, ((Get-Item $setup).Length / 1MB))
