# Builds the download: release\FireRemote-<version>.zip. Needs Rust and the Windows SDK.
# driver\package\FireRemoteFix.dll must already be built (see driver\build.cmd).
param([string]$Kit = "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.0.26100.0\x64")
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot; $drv = "$root\driver\package"
if (-not (Test-Path "$drv\FireRemoteFix.dll")) { throw 'Build the driver first: driver\build.cmd' }
$version = [regex]::Match((Get-Content "$root\Cargo.toml" -Raw), '(?m)^version = "(.+?)"').Groups[1].Value
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "$root\target" }
# Rust puts source paths in its error messages; this keeps your user name out of the download.
$env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~ --remap-path-prefix=$root=fire-remote"
Push-Location $root
try { cmd /c "cargo build --release --locked 2>&1"; if ($LASTEXITCODE) { throw 'cargo build failed' } } finally { Pop-Location }
Push-Location $drv
try { Remove-Item FireRemoteFix.cat -ErrorAction SilentlyContinue; & "$Kit\makecat.exe" ..\FireRemoteFix.cdf | Out-Null; if ($LASTEXITCODE) { throw 'makecat failed' } } finally { Pop-Location }
$name = "FireRemote-$version"; $out = "$root\release\$name"
if (Test-Path $out) { Remove-Item $out -Recurse -Force }
New-Item "$out\driver" -ItemType Directory -Force | Out-Null
Copy-Item "$target\release\fire-remote.exe" "$out\FireRemote.exe"
Copy-Item "$root\installer\*" $out
Copy-Item "$root\LICENSE" "$out\LICENSE.txt"; Copy-Item "$root\THIRD_PARTY.txt" $out
Copy-Item "$drv\FireRemoteFix.inf", "$drv\FireRemoteFix.dll", "$drv\FireRemoteFix.cat" "$out\driver"
Compress-Archive "$out\*" "$out.zip" -Force
[IO.File]::WriteAllText("$root\release\SHA256SUMS.txt", "$((Get-FileHash "$out.zip").Hash.ToLower())  $name.zip`n")
Get-Item "$out.zip" | ForEach-Object { "$($_.Name) $([math]::Round($_.Length/1KB)) KB" }
