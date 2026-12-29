# Removes the app, the driver and the certificate. Windows' own driver takes over again.
# Your button layout in %APPDATA%\FireRemote is kept.
. "$PSScriptRoot\common.ps1"
if (-not (Test-Admin)) { Restart-AsAdmin $PSCommandPath; exit }
if ((Read-Host 'Remove Fire Remote, its driver and its certificate? Type Y to continue') -notmatch '^\s*y') { exit }
Stop-App
Remove-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name FireRemote -ErrorAction SilentlyContinue
Remove-Item $LINK -ErrorAction SilentlyContinue
Remove-Fix
if ((Get-FixPackages).Count + (Get-FixCerts).Count) { Write-Host 'Something could not be removed (see above), so the uninstaller was left in place. Restart and try again.' -ForegroundColor Yellow }
else { Remove-Item $UNINSTALL_KEY -Recurse -ErrorAction SilentlyContinue; Remove-Item $APP -Recurse -Force -ErrorAction SilentlyContinue; Write-Host 'Fire Remote is removed.' -ForegroundColor Green }
Read-Host 'Press Enter to close'
