# Shared by setup.ps1 and uninstall.ps1.
$SUBJECT = 'CN=Fire Remote Fix (this PC only)'
$SUPPORTED = "$PSScriptRoot\driver\FireRemoteFix.inf" # lists the supported remotes
Add-Type @'
using System; using System.ComponentModel; using System.Runtime.InteropServices;
public static class NewDev {
  [DllImport("newdev.dll", CharSet=CharSet.Unicode, SetLastError=true)]
  static extern bool UpdateDriverForPlugAndPlayDevicesW(IntPtr h, string hwid, string inf, uint flags, out bool reboot);
  public static bool Force(string hwid, string inf) { bool r;
    if (!UpdateDriverForPlugAndPlayDevicesW(IntPtr.Zero, hwid, inf, 1, out r)) { int e = Marshal.GetLastWin32Error(); throw new Exception("Windows refused the driver: 0x" + e.ToString("X8") + " " + new Win32Exception(e).Message); }
    return r; } }
'@
function Get-SupportedIds($inf) { @(Select-String -LiteralPath $inf -Pattern '^\s*%\w+%\s*=\s*Fix\s*,\s*(BTHLEDevice\\[^\s;]+)' | ForEach-Object { $_.Matches[0].Groups[1].Value }) }
function Get-Remote($id = (Get-SupportedIds $SUPPORTED)) {
  Get-PnpDevice -PresentOnly -ErrorAction SilentlyContinue | Where-Object { $d = $_.InstanceId; @($id | Where-Object { $d.StartsWith($_, 'OrdinalIgnoreCase') }).Count }
}
function Install-ForModel($id, $inf) { [NewDev]::Force($id, $inf) }
# Gives every paired remote that this setup file supports its driver. True if Windows wants a restart.
function Set-RemoteDriver($inf) {
  $reboot = $false
  foreach ($id in (Get-SupportedIds $inf)) { if (Get-Remote $id) { if (Install-ForModel $id $inf) { $reboot = $true } } }
  $reboot
}
function Get-RemoteInf { @(Get-Remote | ForEach-Object { (Get-PnpDeviceProperty -InstanceId $_.InstanceId -KeyName DEVPKEY_Device_DriverInfPath).Data }) }
function Get-Models { (Get-SupportedIds $SUPPORTED | ForEach-Object { if ($_ -match 'VID&..(\w{4})_PID&(\w{4})') { "VID $($Matches[1]), PID $($Matches[2])".ToUpper() } }) -join ' or ' }
function Show-Remote {
  Get-Remote | ForEach-Object { $id = $_.InstanceId; $p = { param($k) (Get-PnpDeviceProperty -InstanceId $id -KeyName $k -ErrorAction SilentlyContinue).Data }
    Write-Host "  $($_.FriendlyName): $($_.Status) $($_.Problem), setup file $(& $p 'DEVPKEY_Device_DriverInfPath')"
    & $p 'DEVPKEY_Device_Children' | Where-Object { $_ } | ForEach-Object { Write-Host "    input device: $_" } }
}
function Save-Diagnostics($dir) {
  Get-Content "$env:WINDIR\INF\setupapi.dev.log" -Tail 150 -ErrorAction SilentlyContinue | Out-File "$dir\setup_tail.txt" -Encoding utf8
  Get-WinEvent -FilterHashtable @{LogName='System','Microsoft-Windows-Kernel-PnP/Configuration','Microsoft-Windows-DriverFrameworks-UserMode/Operational','Microsoft-Windows-CodeIntegrity/Operational';StartTime=(Get-Date).AddMinutes(-5)} -ErrorAction SilentlyContinue |
    ForEach-Object { "$($_.TimeCreated) $($_.ProviderName) [$($_.Id)] $($_.Message -replace '\s+',' ')" } | Out-File "$dir\events.txt" -Encoding utf8
}
function Get-FixPackages { @(Get-ChildItem "$env:WINDIR\INF\oem*.inf" | Where-Object { Select-String -Path $_.FullName -Pattern 'CatalogFile\s*=\s*FireRemoteFix\.cat' -Quiet } | ForEach-Object { $_.Name }) }
function Get-FixCerts { @('LocalMachine\Root', 'LocalMachine\TrustedPublisher', 'CurrentUser\My' | ForEach-Object { Get-ChildItem "Cert:\$_" } | Where-Object { $_.Subject -eq $SUBJECT }) }
# Removes our driver packages and certificates, except the ones listed.
function Remove-Fix($keepInf = @(), $keepCert = @()) {
  foreach ($n in (Get-FixPackages | Where-Object { $_ -notin $keepInf })) { & pnputil.exe /delete-driver $n /uninstall /force | Out-Host }
  Get-FixCerts | Where-Object { $_.Thumbprint -notin $keepCert } | Remove-Item
  $left = @(Get-FixPackages | Where-Object { $_ -notin $keepInf }).Count + @(Get-FixCerts | Where-Object { $_.Thumbprint -notin $keepCert }).Count
  if ($left) { Write-Host "WARNING: $left item(s) could not be removed." -ForegroundColor Yellow }
}
$APP = "$env:ProgramFiles\FireRemote"; $LINK = "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\Fire Remote.lnk"
$UNINSTALL_KEY = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\FireRemote'
function Stop-App { Get-Process FireRemote -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq "$APP\FireRemote.exe" } | ForEach-Object { $_.Kill(); [void]$_.WaitForExit(5000) } }
function Test-Admin { ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole('Administrators') }
function Restart-AsAdmin($script) {
  try { Start-Process powershell.exe -Verb RunAs -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File `"$script`"" }
  catch { Write-Host 'Admin rights are needed, so nothing was changed.' -ForegroundColor Yellow; Read-Host 'Press Enter to close' }
}
