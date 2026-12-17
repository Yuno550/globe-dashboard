# Checks a built installer on a CI machine: installs it quietly for this user
# (no administrator rights), checks the program, its icon, the Start-menu
# shortcut and the uninstall entry, starts the installed program once, then
# uninstalls it and checks that it is gone.
#   pwsh tools/release/test-installer.ps1 -Installer dist/installer/<setup>.exe -Flavor basic
param(
  [Parameter(Mandatory)][string]$Installer,
  [Parameter(Mandatory)][ValidateSet("basic", "full")][string]$Flavor
)
$ErrorActionPreference = "Stop"
$setup = (Resolve-Path $Installer).Path
$tmp = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { [System.IO.Path]::GetTempPath() }
if ($Flavor -eq "full") {
  $appName = "Globe Dashboard (voice + ask)"; $guid = "{624EE673-4FAB-41CF-85AB-8614DC55A6B6}"; $folder = "Globe Dashboard Full"
} else {
  $appName = "Globe Dashboard"; $guid = "{93B92A7B-08E6-4019-A5E8-F8BF43F58C33}"; $folder = "Globe Dashboard"
}
$dir = Join-Path $env:LOCALAPPDATA "Programs\$folder"
$lnk = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\$appName.lnk"
$key = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\${guid}_is1"
$log = Join-Path $tmp "install-$Flavor.log"

function Check($ok, $what) {
  if (-not $ok) { throw "FAILED: $what" }
  Write-Host "ok: $what"
}

# 1. Install quietly, for this user.
$p = Start-Process -FilePath $setup -ArgumentList @("/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/LOG=`"$log`"") -Wait -PassThru
if ($p.ExitCode -ne 0) { Get-Content $log -ErrorAction SilentlyContinue | Select-Object -Last 40; throw "installer exit code $($p.ExitCode)" }
Check (Test-Path (Join-Path $dir "globe-dashboard.exe")) "the program is in $dir (this user's Programs folder)"
Check (Test-Path (Join-Path $dir "globe-dashboard.ico")) "the app icon is installed"
$vi = (Get-Item (Join-Path $dir "globe-dashboard.exe")).VersionInfo
Write-Host "  program: $($vi.ProductName) $($vi.ProductVersion) / $($vi.FileDescription)"
Check ($vi.ProductName -eq "Globe Dashboard") "the program carries its name and version (and its icon) inside"
Check (Test-Path (Join-Path $dir "unins000.exe")) "the uninstaller is installed"
Check (Test-Path (Join-Path $dir ".env.example")) ".env.example is next to the program"
if ($Flavor -eq "full") { Check (Test-Path (Join-Path $dir "globe-whisper.exe")) "the Whisper helper is installed" }
Check (Test-Path $lnk) "Start-menu shortcut: $lnk"
$sh = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk)
Check ($sh.TargetPath -like "*\globe-dashboard.exe") "the shortcut opens the program ($($sh.TargetPath))"
Check ($sh.IconLocation -like "*globe-dashboard.ico*") "the shortcut has the app icon ($($sh.IconLocation))"
Check (Test-Path $key) "uninstall entry in Settings > Apps (per user, HKCU)"
$entry = Get-ItemProperty $key
Write-Host "  name: $($entry.DisplayName)  version: $($entry.DisplayVersion)  icon: $($entry.DisplayIcon)"
Check ($entry.DisplayName -eq $appName) "the entry's name"
Check ($entry.DisplayIcon -like "*globe-dashboard.ico*") "the entry's icon"
Check (-not (Test-Path "HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\${guid}_is1")) "nothing written for all users"

# 2. The installed program starts and knows it was installed.
$env:OPEN_BROWSER = "false"
$app = Start-Process -FilePath (Join-Path $dir "globe-dashboard.exe") -ArgumentList @("--no-browser", "--port", "8797") -WorkingDirectory $dir -PassThru
try {
  $st = $null
  for ($i = 0; $i -lt 40 -and -not $st; $i++) {
    Start-Sleep -Seconds 1
    try { $st = Invoke-RestMethod -Uri "http://127.0.0.1:8797/api/update/status" -TimeoutSec 5 } catch { }
  }
  Check ($null -ne $st) "the installed program answers"
  Write-Host ("  update status: current {0}, flavor {1}, installed {2}, enabled {3}" -f $st.current, $st.flavor, $st.installed, $st.enabled)
  Check ($st.installed -eq $true) "the program sees it was installed"
  Check ($st.flavor -eq $Flavor) "the program is the $Flavor build"
  Check ($entry.DisplayVersion -eq $st.current) "the uninstall entry shows the program's own version"
} finally {
  Stop-Process -Id $app.Id -Force -ErrorAction SilentlyContinue
  Start-Sleep -Seconds 2
}

# 3. Uninstall. The uninstaller hands over to a copy of itself and returns at
# once, so wait until its files are gone.
Start-Process -FilePath (Join-Path $dir "unins000.exe") -ArgumentList @("/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART") -Wait
for ($i = 0; $i -lt 60 -and (Test-Path (Join-Path $dir "globe-dashboard.exe")); $i++) { Start-Sleep -Seconds 1 }
for ($i = 0; $i -lt 30 -and (Test-Path $key); $i++) { Start-Sleep -Seconds 1 }
Check (-not (Test-Path (Join-Path $dir "globe-dashboard.exe"))) "uninstall removed the program"
Check (-not (Test-Path (Join-Path $dir "data"))) "uninstall removed the saved data"
Check (-not (Test-Path $lnk)) "uninstall removed the Start-menu shortcut"
Check (-not (Test-Path $key)) "uninstall removed the uninstall entry"
Write-Host "installer test passed ($Flavor)"
