# Run as admin. Removes the Fire Remote app, the driver package and the certificate.
# Windows' own driver takes over again. Your button settings (%APPDATA%\FireRemote) are kept.
. "$PSScriptRoot\common.ps1"
Stop-App
Remove-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name FireRemote -ErrorAction SilentlyContinue
Remove-Item $LINK -ErrorAction SilentlyContinue
Remove-Fix
if (Test-Path $APP) { Remove-Item $APP -Recurse -Force }
Show-Remote
Write-Host 'Done.'
Read-Host 'Press Enter to close'
