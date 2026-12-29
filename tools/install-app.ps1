# Run as admin. Installs or updates the app only; the driver and your button layout are not touched.
# The version being replaced is put back if the new one does not start.
param([string]$Exe = "$PSScriptRoot\..\target\release\fire-remote.exe")
$ErrorActionPreference = 'Stop'
$APP = "$env:ProgramFiles\FireRemote"; $to = "$APP\FireRemote.exe"; $old = "$APP\FireRemote.previous.exe"
$LINK = "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\Fire Remote.lnk"
function Stop-App { Get-Process FireRemote -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $to } | ForEach-Object { $_.Kill(); [void]$_.WaitForExit(5000) } }
function Start-App { Start-Process explorer.exe "`"$to`""; for ($i = 0; $i -lt 20; $i++) { Start-Sleep -Milliseconds 500; $p = Get-Process FireRemote -ErrorAction SilentlyContinue; if ($p) { Start-Sleep 1; return -not $p.HasExited } }; $false } # through Explorer, so it does not run as admin
$swapped = $false
try {
  if (-not (Test-Path $Exe)) { throw "Build it first: $Exe is missing." }
  New-Item $APP -ItemType Directory -Force | Out-Null
  Stop-App
  if (Test-Path $to) { Copy-Item $to $old -Force; $swapped = $true }
  Copy-Item $Exe $to -Force
  if (-not (Test-Path $LINK)) { $l = (New-Object -ComObject WScript.Shell).CreateShortcut($LINK); $l.TargetPath = $to; $l.Save() }
  if (-not (Start-App)) { throw 'the new version did not start' }
  Write-Host "SUCCESS: Fire Remote $((Get-Item $to).VersionInfo.ProductVersion) is running." -ForegroundColor Green
} catch {
  Write-Host "FAILED: $_" -ForegroundColor Red
  if ($swapped) { Stop-App; Copy-Item $old $to -Force; if (Start-App) { Write-Host 'The previous version is back.' } }
}
Read-Host 'Press Enter to close'
