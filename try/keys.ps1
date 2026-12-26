$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force shots | Out-Null
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class K {
  [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint x, uint y, uint data, UIntPtr extra);
}
"@
function Set-Key([byte]$key, [bool]$down, [uint32]$more = 0) {
  $flags = $more; if (-not $down) { $flags = $flags -bor 2 }
  [K]::keybd_event($key, 0, $flags, [UIntPtr]::Zero); Start-Sleep -Milliseconds 120
}
$listen = Start-Process target\debug\examples\listen.exe -ArgumentList "9 F9 Control+Shift+F8 F8 MouseBack ControlRight KeyM" -RedirectStandardOutput shots\keys.txt -PassThru -WindowStyle Hidden
Start-Sleep 2
Set-Key 0x78 $true; Set-Key 0x78 $false
Set-Key 0x11 $true; Set-Key 0x10 $true; Set-Key 0x77 $true; Set-Key 0x77 $false; Set-Key 0x10 $false; Set-Key 0x11 $false
Set-Key 0x77 $true; Set-Key 0x77 $false
[K]::mouse_event(0x80, 0, 0, 1, [UIntPtr]::Zero); Start-Sleep -Milliseconds 120; [K]::mouse_event(0x100, 0, 0, 1, [UIntPtr]::Zero); Start-Sleep -Milliseconds 120
Set-Key 0xA3 $true 1; Set-Key 0xA3 $false 1
Set-Key 0x4D $true; Set-Key 0x4D $false
$listen.WaitForExit(); Get-Content shots\keys.txt
"processor time: $($listen.TotalProcessorTime.TotalMilliseconds) ms in 9 s"
