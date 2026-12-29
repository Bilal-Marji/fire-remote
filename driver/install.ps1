# Run as admin. Installs the one-byte fix for ONE remote model (Amazon 0171:042F).
#  1. makes a one-time signing certificate and trusts it on this PC
#  2. signs the package, then destroys the private key so nothing else can ever be signed with it
#  3. installs the driver, then the Fire Remote app (Program Files + Start menu)
# If the driver step fails, whatever was installed before is put back.
$ErrorActionPreference = 'Stop'
$dir = $PSScriptRoot; $pkg = "$dir\package"; $subject = 'CN=Fire Remote Fix (this PC only)'; $oldInf = @(); $oldCert = @()
Start-Transcript "$dir\install_log.txt" -Force | Out-Null
$ok = $false; $began = $false
try {
  if (-not ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole('Administrators')) { throw 'Please run this as admin.' }
  . "$dir\common.ps1"
  $kit = "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.0.26100.0\x64"
  $oldInf = @(Get-FixPackages); $oldCert = @(Get-FixCerts | ForEach-Object { $_.Thumbprint } | Select-Object -Unique)
  $began = $true
  Write-Host '1/3 Certificate...'
  $cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject $subject -KeyUsage DigitalSignature -KeyAlgorithm RSA -KeyLength 3072 -HashAlgorithm SHA256 -KeyExportPolicy NonExportable -CertStoreLocation Cert:\CurrentUser\My -NotAfter (Get-Date).AddYears(10)
  $cert.Thumbprint | Out-File "$dir\certificate_thumbprint.txt" -Encoding ascii
  $public = New-Object Security.Cryptography.X509Certificates.X509Certificate2 (, $cert.RawData)
  foreach ($name in 'Root', 'TrustedPublisher') { $s = New-Object Security.Cryptography.X509Certificates.X509Store $name, 'LocalMachine'; $s.Open('ReadWrite'); $s.Add($public); $s.Close() }
  Write-Host '2/3 Signing...'
  Remove-Item "$pkg\FireRemoteFix.cat" -ErrorAction SilentlyContinue
  Push-Location $pkg
  try { & "$kit\makecat.exe" "$dir\FireRemoteFix.cdf" | Out-Host; if ($LASTEXITCODE) { throw 'makecat failed' }
        & "$kit\signtool.exe" sign /fd SHA256 /s My /sha1 $cert.Thumbprint FireRemoteFix.cat | Out-Host; if ($LASTEXITCODE) { throw 'signing failed' }
        foreach ($f in 'FireRemoteFix.inf', 'FireRemoteFix.dll') { & "$kit\signtool.exe" verify /pa /c FireRemoteFix.cat $f | Out-Host; if ($LASTEXITCODE) { throw "signature check failed for $f" } }
  } finally { Pop-Location; Remove-Item "Cert:\CurrentUser\My\$($cert.Thumbprint)" -DeleteKey }
  Write-Host '3/3 Installing...'
  & pnputil.exe /add-driver "$pkg\FireRemoteFix.inf" | Out-Host
  if ($LASTEXITCODE -notin 0, 259, 3010) { Save-Diagnostics $dir; throw "Windows did not accept the driver package (code $LASTEXITCODE)" }
  if (-not (Get-Remote)) {
    Write-Host "`
  The remote is not paired. In the Bluetooth window: Add device > Bluetooth," -ForegroundColor Cyan
    Write-Host '  hold HOME on the remote until it appears, then pick it. Waiting up to 4 minutes...' -ForegroundColor Cyan
    Start-Process 'ms-settings:bluetooth'
    for ($i = 0; $i -lt 120 -and -not (Get-Remote); $i++) { Start-Sleep 2 }
    if (-not (Get-Remote)) { throw 'the remote was not paired in time' }
    Start-Sleep 5
  }
  $reboot = $false; $d = Get-Remote | Select-Object -First 1
  $new = @(Get-FixPackages | Where-Object { $_ -notin $oldInf })
  if ($new.Count -ne 1) { throw "expected one new driver package, found $($new.Count)" }
  $using = { (Get-PnpDeviceProperty -InstanceId $d.InstanceId -KeyName DEVPKEY_Device_DriverInfPath).Data }
  if ((& $using) -ne $new[0]) { try { $reboot = Set-RemoteDriver "$pkg\FireRemoteFix.inf" } catch { Save-Diagnostics $dir; throw } }
  for ($i = 0; $i -lt 10; $i++) { Start-Sleep 2; $d = Get-Remote | Select-Object -First 1; if ($d.Status -eq 'OK') { break } }
  Show-Remote
  if ((& $using) -ne $new[0]) { Save-Diagnostics $dir; throw "Windows kept a different driver ($(& $using))" }
  if ($d.Status -eq 'OK') { $ok = $true; Write-Host "`nDriver is running." -ForegroundColor Green }
  elseif ($reboot) { $ok = $true; Write-Host "`nInstalled, but Windows wants a restart to finish." -ForegroundColor Yellow }
  else { Save-Diagnostics $dir; throw "the driver installed but did not start ($($d.Problem))" }
} catch { Write-Host "`nFAILED: $_" -ForegroundColor Red }
if (-not $ok -and $began) { Write-Host 'Undoing...'
  try { Remove-Fix $oldInf $oldCert
        if ($oldInf.Count -and (Get-Remote)) { Set-RemoteDriver "$env:WINDIR\INF\$($oldInf[0])" | Out-Null; Write-Host 'The previous version is back in place.' } }
  catch { Write-Host "Could not restore the previous version: $_" -ForegroundColor Red } }
if ($ok) {
  try {
    Remove-Fix $new @($cert.Thumbprint)
    Write-Host 'Installing the Fire Remote app...'
    Stop-App; New-Item $APP -ItemType Directory -Force | Out-Null
    Copy-Item "$dir\..\legacy\FireRemote.exe", "$dir\uninstall.ps1", "$dir\common.ps1" $APP -Force
    $l = (New-Object -ComObject WScript.Shell).CreateShortcut($LINK); $l.TargetPath = "$APP\FireRemote.exe"; $l.Save()
    Show-Remote
    Start-Process explorer.exe "`"$APP\FireRemote.exe`""      # through Explorer, so the app does not run as admin
    Write-Host "`nSUCCESS: driver and app are installed. Fire Remote is opening now." -ForegroundColor Green
  } catch { Write-Host "`nThe driver is fine, but the app step FAILED: $_" -ForegroundColor Red }
}
Stop-Transcript | Out-Null
Read-Host 'Press Enter to close'
