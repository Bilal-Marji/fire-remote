# Installs or updates Fire Remote: a small driver for the remote, and the app. Needs admin.
#   -Check   only look at this PC and the package; change nothing (no admin needed)
param([switch]$Check)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\common.ps1"
$from = $PSScriptRoot; $files = 'FireRemoteFix.inf', 'FireRemoteFix.dll', 'FireRemoteFix.cat'

function Test-DriverCurrent { # the same driver is already installed, trusted, and not failing
  $same = @(Get-FixPackages | Where-Object { (Get-FileHash "$env:WINDIR\INF\$_").Hash -eq (Get-FileHash "$from\driver\FireRemoteFix.inf").Hash })
  if (-not $same.Count -or -not (Get-FixCerts)) { return $false }
  $d = Get-Remote | Select-Object -First 1
  return (-not $d) -or ($d.Status -eq 'OK' -and (Get-PnpDeviceProperty -InstanceId $d.InstanceId -KeyName DEVPKEY_Device_DriverInfPath).Data -in $same)
}

function Install-Driver {
  $oldInf = @(Get-FixPackages); $oldCert = @(Get-FixCerts | ForEach-Object { $_.Thumbprint } | Select-Object -Unique)
  try {
    # Sign inside Program Files, where only admins can change the files between signing and installing.
    $pkg = "$APP\driver"; New-Item $pkg -ItemType Directory -Force | Out-Null
    foreach ($f in $files) { Copy-Item "$from\driver\$f" $pkg -Force }
    Write-Host '  Making a certificate for this PC and signing the driver...'
    $cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject $SUBJECT -KeyUsage DigitalSignature -KeyAlgorithm RSA -KeyLength 3072 -HashAlgorithm SHA256 -KeyExportPolicy NonExportable -CertStoreLocation Cert:\CurrentUser\My -NotAfter (Get-Date).AddYears(10)
    try {
      $public = New-Object Security.Cryptography.X509Certificates.X509Certificate2 (, $cert.RawData)
      foreach ($name in 'Root', 'TrustedPublisher') { $s = New-Object Security.Cryptography.X509Certificates.X509Store $name, 'LocalMachine'; $s.Open('ReadWrite'); $s.Add($public); $s.Close() }
      $sig = Set-AuthenticodeSignature "$pkg\FireRemoteFix.cat" $cert -HashAlgorithm SHA256
      if ($sig.Status -ne 'Valid') { throw "signing failed: $($sig.StatusMessage)" }
    } finally { Remove-Item "Cert:\CurrentUser\My\$($cert.Thumbprint)" -DeleteKey } # nothing else can ever be signed with it
    if (Get-ChildItem Cert:\CurrentUser\My | Where-Object { $_.Thumbprint -eq $cert.Thumbprint }) { throw 'the signing key could not be destroyed' }

    Write-Host '  Installing the driver...'
    & pnputil.exe /add-driver "$pkg\FireRemoteFix.inf" | Out-Host
    if ($LASTEXITCODE -notin 0, 259, 3010) { throw "Windows did not accept the driver (code $LASTEXITCODE)" }
    $new = @(Get-FixPackages | Where-Object { $_ -notin $oldInf })
    if ($new.Count -ne 1) { throw "expected one new driver package, found $($new.Count)" }
    if (-not (Get-Remote)) {
      Write-Host "`n  Now pair the remote. In the window that opens: Add device > Bluetooth, then hold`n  HOME on the remote until it shows up. Waiting up to 4 minutes..." -ForegroundColor Cyan
      Start-Process 'ms-settings:bluetooth'
      for ($i = 0; $i -lt 120 -and -not (Get-Remote); $i++) { Start-Sleep 2 }
      if (-not (Get-Remote)) { throw 'no supported remote was paired in time (it must be VID 0171, PID 042F)' }
      Start-Sleep 5
    }
    $using = { (Get-PnpDeviceProperty -InstanceId (Get-Remote | Select-Object -First 1).InstanceId -KeyName DEVPKEY_Device_DriverInfPath).Data }
    $reboot = $false
    if ((& $using) -ne $new[0]) { $reboot = Set-RemoteDriver "$pkg\FireRemoteFix.inf" }
    for ($i = 0; $i -lt 10; $i++) { Start-Sleep 2; $d = Get-Remote | Select-Object -First 1; if ($d.Status -eq 'OK') { break } }
    if ((& $using) -ne $new[0]) { throw "Windows kept a different driver ($(& $using))" }
    if ($d.Status -ne 'OK' -and -not $reboot) { throw "the driver was installed but did not start ($($d.Problem))" }
    if ($reboot) { Write-Host '  Windows wants a restart to finish.' -ForegroundColor Yellow }
    Remove-Fix $new @($cert.Thumbprint) # older versions
  } catch {
    $why = $_
    Save-Diagnostics $APP
    Write-Host "  $why`n  Undoing the driver step..." -ForegroundColor Yellow
    Remove-Fix $oldInf $oldCert
    if ($oldInf.Count -and (Get-Remote)) { [void](Set-RemoteDriver "$env:WINDIR\INF\$($oldInf[0])"); Write-Host '  The previous driver is back.' }
    throw $why
  }
}

function Start-App { # through Explorer, so it does not run as admin
  Start-Process explorer.exe "`"$APP\FireRemote.exe`""
  for ($i = 0; $i -lt 20; $i++) { Start-Sleep -Milliseconds 500; $p = Get-Process FireRemote -ErrorAction SilentlyContinue | Select-Object -First 1; if ($p) { Start-Sleep 1; return -not $p.HasExited } }
  return $false
}

function Install-App {
  $to = "$APP\FireRemote.exe"; $old = "$APP\FireRemote.previous.exe"
  Stop-App
  if (Test-Path $to) { Copy-Item $to $old -Force }
  Copy-Item "$from\FireRemote.exe" $to -Force
  if (-not (Start-App)) {
    if (Test-Path $old) { Stop-App; Copy-Item $old $to -Force; [void](Start-App); Write-Host '  The previous app is back.' }
    throw 'the new app did not start'
  }
  Copy-Item "$from\uninstall.ps1", "$from\common.ps1", "$from\LICENSE.txt" $APP -Force
  $l = (New-Object -ComObject WScript.Shell).CreateShortcut($LINK); $l.TargetPath = $to; $l.Save()
  New-Item $UNINSTALL_KEY -Force | Out-Null # shows up in Settings > Apps
  $v = @{ DisplayName = 'Fire Remote (unofficial)'; DisplayVersion = (Get-Item $to).VersionInfo.ProductVersion; Publisher = 'Fire Remote open source project'; DisplayIcon = $to; InstallLocation = $APP
          UninstallString = "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$APP\uninstall.ps1`"" }
  foreach ($k in $v.Keys) { Set-ItemProperty $UNINSTALL_KEY $k $v[$k] }
  foreach ($k in 'NoModify', 'NoRepair') { Set-ItemProperty $UNINSTALL_KEY $k 1 -Type DWord }
}

$problems = @(@('FireRemote.exe', 'uninstall.ps1', 'LICENSE.txt') + ($files | ForEach-Object { "driver\$_" }) | Where-Object { -not (Test-Path "$from\$_") } | ForEach-Object { "$_ is missing. Unzip the whole download first." })
$os = [Environment]::OSVersion.Version
if ($env:PROCESSOR_ARCHITECTURE -ne 'AMD64') { $problems += 'This needs 64-bit Windows on an Intel or AMD processor.' }
if ($os.Build -lt 17134) { $problems += 'This Windows version is too old.' }
$current = -not $problems.Count -and (Test-DriverCurrent)
if ($Check) {
  "Windows build $($os.Build), problems: $($problems.Count)"; $problems
  "remote paired: $([bool](Get-Remote)); driver already up to date: $current"; exit $problems.Count
}
if ($problems.Count) { $problems | ForEach-Object { Write-Host $_ -ForegroundColor Red }; Read-Host 'Press Enter to close'; exit 1 }
if (-not (Test-Admin)) { Restart-AsAdmin $PSCommandPath; exit }

Write-Host "Fire Remote setup (unofficial, not affiliated with Amazon)`n" -ForegroundColor Cyan
if ($os.Build -lt 22000) { Write-Host "This has only been tested on Windows 11.`n" -ForegroundColor Yellow }
if ($current) { Write-Host 'The driver is already up to date, so only the app will be updated.' }
else { Write-Host @'
This will:
  - make a certificate on this PC and add it to the PC's trusted lists (Trusted Root and Trusted Publishers).
    Its signing key is destroyed right after use, so nothing else can be signed with it.
  - install a small driver, used only for this remote model (VID 0171, PID 042F)
  - install the app in Program Files
You can undo all of it in Settings > Apps > Fire Remote > Uninstall.
'@ }
if ((Read-Host "`nType Y to continue") -notmatch '^\s*y') { Write-Host 'Nothing was changed.'; Start-Sleep 2; exit }
try {
  if (-not $current) { Write-Host "`n1/2 Driver"; Install-Driver }
  Write-Host '2/2 App'; Install-App
  Write-Host "`nSUCCESS: Fire Remote $((Get-Item "$APP\FireRemote.exe").VersionInfo.ProductVersion) is running." -ForegroundColor Green
} catch { Write-Host "`nFAILED: $_" -ForegroundColor Red; Write-Host "If you report this, setup_tail.txt and events.txt in $APP can help. Read them first: they can name other devices on your PC." }
Read-Host 'Press Enter to close'
