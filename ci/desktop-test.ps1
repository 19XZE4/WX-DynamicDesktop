# Runs the app on a real Windows desktop and checks that the sky lands behind the icons,
# survives an Explorer restart, and leaves the wallpaper as it was.
param([string]$Exe, [string]$Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$log = "$env:LOCALAPPDATA\WX-DynamicDesktop\log.txt"

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Win {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string t);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr p, IntPtr a, string c, string t);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
}
'@

function Shot([string]$name) {
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
    $bmp.Save("$Out\$name.png")
    # The clear noon sky is clearly blue at the top right corner, away from icons and windows.
    $p = $bmp.GetPixel($b.Width - 20, 20)
    # A small copy in the job log, readable where the artifact store is not.
    $small = New-Object System.Drawing.Bitmap $bmp, 480, 360
    $ms = New-Object System.IO.MemoryStream
    $small.Save($ms, [System.Drawing.Imaging.ImageFormat]::Jpeg)
    Write-Host "SHOT $name $([Convert]::ToBase64String($ms.ToArray()))"
    $g.Dispose(); $bmp.Dispose(); $small.Dispose()
    Write-Host "$name top right: $p"
    return $p
}
function IsSky($p) { return $p.B -gt 140 -and $p.R -lt 90 -and $p.G -gt 60 -and $p.G -lt 140 }
function WaitLog([string]$text, [int]$count) {
    for ($i = 0; $i -lt 40; $i++) {
        if ((Test-Path $log) -and @(Select-String -Path $log -SimpleMatch $text).Count -ge $count) { return }
        Start-Sleep -Milliseconds 500
    }
    if (Test-Path $log) { Get-Content $log | Write-Host }
    throw "the log never showed '$text' $count time(s)"
}

Get-Process explorer -ErrorAction SilentlyContinue | Out-String | Write-Host
if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { Start-Process explorer.exe }
for ($i = 0; $i -lt 60 -and [Win]::FindWindowW('Progman', 'Program Manager') -eq 0; $i++) { Start-Sleep 1 }
(New-Object -ComObject Shell.Application).MinimizeAll()
Start-Sleep 5

$env:WXDD_TEST = "1"  # a fixed clear noon
$failures = @()
$before = Shot '1-before'
$app = Start-Process $Exe -PassThru
WaitLog 'attached:' 1
Start-Sleep 3
if (-not (IsSky (Shot '2-running'))) { $failures += 'sky not visible after start' }

$cpu = $app.TotalProcessorTime
Start-Sleep 10
$app.Refresh()
$used = ($app.TotalProcessorTime - $cpu).TotalMilliseconds / 10000 * 100
Write-Host ("one core: {0:N1}%  private memory: {1:N1} MB  (software rendering, so not a real PC's figures)" -f $used, ($app.PrivateMemorySize64 / 1MB))

Stop-Process -Name explorer -Force
Start-Sleep 3
if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { Start-Process explorer.exe }
WaitLog 'attached:' 2
Start-Sleep 5
(New-Object -ComObject Shell.Application).MinimizeAll()
Start-Sleep 3
if (-not (IsSky (Shot '3-explorer-restarted'))) { $failures += 'sky not visible after Explorer restarted' }

[void][Win]::PostMessageW([Win]::FindWindowW('WXDynamicDesktop', 'WX-DynamicDesktop'), 0x10, 0, 0)
if (-not $app.WaitForExit(5000)) { $failures += 'did not close'; $app.Kill() }
Start-Sleep 3
$after = Shot '4-closed'
if ($after.ToArgb() -ne $before.ToArgb()) { $failures += "wallpaper not restored: $before became $after" }

Copy-Item $log $Out
Get-Content $log | Write-Host
if ($failures) { throw ($failures -join '; ') }
Write-Host 'all checks passed'
