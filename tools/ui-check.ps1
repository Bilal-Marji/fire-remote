# Drives a paused development copy of the app and checks the window, menu, typing, saving and memory.
param([string]$Exe)
$ErrorActionPreference = 'Stop'
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class U {
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string t);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, string l);
  [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern uint GetGuiResources(IntPtr p, uint f);
  public static IntPtr Find(string cls, uint pid){ IntPtr h=IntPtr.Zero; while((h=FindWindowEx(IntPtr.Zero,h,cls,null))!=IntPtr.Zero){ uint p; GetWindowThreadProcessId(h,out p); if(p==pid) return h; } return IntPtr.Zero; }
}
'@
[void][U]::SetThreadDpiAwarenessContext([IntPtr](-4)) # otherwise Windows rescales the clicks below
$cfg = Join-Path $env:TEMP "fire_remote_dev_$PID.json"; $env:FIRE_REMOTE_CONFIG = $cfg; $bad = 0
function Check($name, $ok) { if ($ok) { "ok    $name" } else { "FAIL  $name"; $script:bad++ } }
function Mem($label) { $p.Refresh(); "      {0}: private {1:N1} MB, working set {2:N1} MB, GDI {3}" -f $label, ($p.PrivateMemorySize64/1MB), ($p.WorkingSet64/1MB), [U]::GetGuiResources($p.Handle, 0) }
function Saved($id) { if (Test-Path $cfg) { (Get-Content $cfg -Raw | ConvertFrom-Json).$id } }
function Click($x, $y) { [void][U]::SetThreadDpiAwarenessContext([IntPtr](-4)); $d = [U]::GetDpiForWindow($ui); $l = [int]($x*$d/96) -bor ([int]($y*$d/96) -shl 16); [void][U]::PostMessage($ui, 0x201, [IntPtr]1, [IntPtr]$l); Start-Sleep -Milliseconds 400 }
function Key($h, $vk) { [void][U]::PostMessage($h, 0x100, [IntPtr]$vk, [IntPtr]0); Start-Sleep -Milliseconds 120 }
function Row($i) { 92 + $i*24 + 12 }
function Type-Own($i, $text, $end) { Click 450 (Row $i); Key $ui 0x28; Key $ui 0x0D; Start-Sleep -Milliseconds 300
  $e = [U]::FindWindowEx($ui, [IntPtr]::Zero, 'EDIT', $null); if ($e -eq [IntPtr]::Zero) { return $false }
  [void][U]::SendMessage($e, 0xC, [IntPtr]0, $text); Key $e $end; Start-Sleep -Milliseconds 300; return ([U]::FindWindowEx($ui, [IntPtr]::Zero, 'EDIT', $null) -eq [IntPtr]::Zero) }
$p = Start-Process $Exe '--dev --tray' -PassThru
try {
  Start-Sleep 2; $hostw = [U]::Find('FireRemoteHost', $p.Id)
  Check 'starts hidden in the tray' ($hostw -ne [IntPtr]::Zero -and [U]::Find('FireRemoteWindow', $p.Id) -eq [IntPtr]::Zero); Mem 'tray only'
  $c0 = $p.TotalProcessorTime.TotalMilliseconds; Start-Sleep 5; $p.Refresh(); Check "no CPU while idle ($($p.TotalProcessorTime.TotalMilliseconds - $c0) ms in 5 s)" ($p.TotalProcessorTime.TotalMilliseconds - $c0 -lt 16)
  [void][U]::PostMessage($hostw, 0x8001, [IntPtr]1, [IntPtr]0x202); Start-Sleep 1; $ui = [U]::Find('FireRemoteWindow', $p.Id)
  Check 'tray click opens the window' ($ui -ne [IntPtr]::Zero); Mem 'window open'
  Click 450 (Row 2); 1..3 | ForEach-Object { Key $ui 0x28 }; Key $ui 0x0D; Start-Sleep -Milliseconds 300
  Check "picking from the list saves (up = $(Saved up))" ((Saved up) -eq 'Volume up')
  Check 'typing your own closes the box' (Type-Own 3 'ctrl+shift+t' 0x0D); Check 'and saves it' ((Saved down) -eq 'ctrl+shift+t')
  [void](Type-Own 4 'ctrl+banana' 0x0D); Check 'a mistake is not saved' ((Saved left) -eq 'Left arrow')
  [void](Type-Own 5 'f5' 0x1B); Check 'Escape cancels' ((Saved right) -eq 'Right arrow')
  Click 120 597; Click 450 (Row 6); Check 'test mode locks the layout' ((Saved center) -eq 'Enter' -and [U]::FindWindowEx($ui, [IntPtr]::Zero, 'EDIT', $null) -eq [IntPtr]::Zero); Click 120 597
  $p.Refresh(); $g0 = [U]::GetGuiResources($p.Handle, 0); 1..40 | ForEach-Object { [void][U]::PostMessage($ui, 0x100, [IntPtr](0x26 + 2*($_ % 2)), [IntPtr]0); Start-Sleep -Milliseconds 20 }; Start-Sleep -Milliseconds 300
  Check 'drawing leaks nothing' ([U]::GetGuiResources($p.Handle, 0) -le $g0 + 2)
  for ($i = 0; $i -lt 5; $i++) { [void][U]::PostMessage($ui, 0x10, [IntPtr]0, [IntPtr]0); Start-Sleep -Milliseconds 300; if ($i -lt 4) { [void][U]::PostMessage($hostw, 0x8001, [IntPtr]1, [IntPtr]0x202); Start-Sleep -Milliseconds 400; $ui = [U]::Find('FireRemoteWindow', $p.Id) } }
  $p.Refresh(); Check 'closing the window keeps the remote running' (-not $p.HasExited -and [U]::Find('FireRemoteWindow', $p.Id) -eq [IntPtr]::Zero); Start-Sleep 2; Mem 'after opening and closing 5 times'
} finally { if (-not $p.HasExited) { $p.Kill() }; Remove-Item $cfg -ErrorAction SilentlyContinue }
if ($bad) { "$bad FAILED"; exit 1 } else { 'ALL PASSED' }
