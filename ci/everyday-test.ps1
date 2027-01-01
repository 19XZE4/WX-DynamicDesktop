# Uses the app like a person would on a real Windows desktop: covers the sky, plays "full
# screen", opens the menu, picks a city, and checks what is saved.
param([string]$Exe, [string]$Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$Exe = (Resolve-Path $Exe).Path
$folder = "$env:LOCALAPPDATA\WX-DynamicDesktop"
$log = "$folder\log.txt"
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$theme = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Desk {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string t);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int how);
}
'@

$failures = @()
function Check([bool]$ok, [string]$what) {
    Write-Host ("{0}  {1}" -f $(if ($ok) { 'ok  ' } else { 'FAIL' }), $what)
    if (-not $ok) { $script:failures += $what }
}
function Shot([string]$name) {
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
    $bmp.Save("$Out\everyday-$name.png")
    # The middle of the screen, also printed as text.
    $part = $bmp.Clone((New-Object System.Drawing.Rectangle 200, 180, 780, 520), $bmp.PixelFormat)
    $ms = New-Object System.IO.MemoryStream
    $part.Save($ms, [System.Drawing.Imaging.ImageFormat]::Jpeg)
    Write-Host "SHOT everyday-$name $([Convert]::ToBase64String($ms.ToArray()))"
    $g.Dispose(); $bmp.Dispose(); $part.Dispose()
}
# The last line starting with $prefix, once it equals $text.
function LogSays([string]$prefix, [string]$text) {
    for ($i = 0; $i -lt 30; $i++) {
        $last = Select-String -Path $log -Pattern "\] ($prefix.*)$" -ErrorAction SilentlyContinue | Select-Object -Last 1
        if ($last -and $last.Matches[0].Groups[1].Value -eq $text) { return $true }
        Start-Sleep -Milliseconds 200
    }
    return $false
}
function Cpu([string]$what) {
    $app.Refresh(); $before = $app.TotalProcessorTime
    Start-Sleep 4
    $app.Refresh()
    $used = ($app.TotalProcessorTime - $before).TotalMilliseconds / 4000 * 100
    Write-Host ("      {0}: {1:N1}% of one core" -f $what, $used)
    return $used
}
function Control { [Desk]::FindWindowW('WXDynamicDesktop', 'WX-DynamicDesktop') }
function Start-App {
    Remove-Item $log -ErrorAction SilentlyContinue
    $script:app = Start-Process $Exe -PassThru
    for ($i = 0; $i -lt 60; $i++) {
        if ((Test-Path $log) -and (Select-String -Path $log -SimpleMatch 'attached:' -Quiet)) { break }
        Start-Sleep -Milliseconds 500
    }
    Start-Sleep 1
}
# Opens the menu as a right click on the icon does, then types.
function Menu([string]$keys, [string]$shot) {
    [void][Desk]::SetCursorPos(500, 500)
    [void][Desk]::PostMessageW((Control), 0x8001, 0, 0x7B)
    Start-Sleep 1
    foreach ($key in $keys -split ' ') { [System.Windows.Forms.SendKeys]::SendWait($key); Start-Sleep -Milliseconds 400 }
    if ($shot) { Shot $shot }
}
function Setting([string]$line) {
    for ($i = 0; $i -lt 10; $i++) {
        if ((Test-Path "$folder\settings.txt") -and (Get-Content "$folder\settings.txt") -contains $line) { return $true }
        Start-Sleep -Milliseconds 300
    }
    return $false
}

$env:WXDD_TEST = '1'
Remove-Item "$folder\settings.txt" -ErrorAction SilentlyContinue
Set-ItemProperty $theme AppsUseLightTheme 1
(New-Object -ComObject Shell.Application).MinimizeAll()
Start-Sleep 2
Start-App

# Covered and uncovered.
Check (LogSays 'covered:' 'covered: 0 of 1, full screen: false, remote: false') 'an empty desktop counts as visible'
Check (LogSays 'pace:' 'pace: Full') 'and gets every frame'
$note = Start-Process powershell -PassThru -ArgumentList '-NoProfile', '-Command', "Add-Type -AssemblyName System.Windows.Forms; `$f = New-Object Windows.Forms.Form; `$f.Text = 'cover'; `$f.WindowState = 'Maximized'; [void]`$f.ShowDialog()"
Check (LogSays 'covered:' 'covered: 1 of 1, full screen: false, remote: false') 'a maximized window counts as covering'
Check (LogSays 'pace:' 'pace: Still') 'and holds the sky still'
Check ((Cpu 'covered') -lt 2) 'almost no work while covered'
$cover = [Desk]::FindWindowW([NullString]::Value, 'cover')
[void][Desk]::ShowWindow($cover, 6)
Check (LogSays 'covered:' 'covered: 0 of 1, full screen: false, remote: false') 'minimizing uncovers it'
Check (LogSays 'pace:' 'pace: Full') 'and lets the sky move again'
Stop-Process $note

# A borderless full-screen window, as many games use.
$game = Start-Process powershell -PassThru -ArgumentList '-NoProfile', '-Command', "Add-Type -AssemblyName System.Windows.Forms; `$f = New-Object Windows.Forms.Form; `$f.Text = 'game'; `$f.FormBorderStyle = 'None'; `$f.WindowState = 'Maximized'; `$f.TopMost = `$true; `$f.Add_Shown({ `$f.Activate() }); [void]`$f.ShowDialog()"
Check (LogSays 'covered:' 'covered: 1 of 1, full screen: true, remote: false') 'a borderless full-screen app is noticed'
Check (LogSays 'pace:' 'pace: Still') 'and holds the sky still too'
Stop-Process $game
Check (LogSays 'covered:' 'covered: 0 of 1, full screen: false, remote: false') 'closing it is noticed'

# Locking, as Windows announces it.
[void][Desk]::PostMessageW((Control), 0x2B1, 7, 0)
Check (LogSays 'locked:' 'locked: yes') 'locking is noticed'
Check ((Cpu 'locked') -lt 2) 'almost no work while locked'
[void][Desk]::PostMessageW((Control), 0x2B1, 8, 0)
Check (LogSays 'locked:' 'locked: no') 'unlocking is noticed'

# The menu.
Menu '{DOWN} {RIGHT}' 'menu-light'
[System.Windows.Forms.SendKeys]::SendWait('{ESC}{ESC}')
# By arrow keys: Pause and Preview share a first letter, which then only selects.
$pause = '{DOWN} {DOWN} {DOWN} {DOWN} {ENTER}'
Menu $pause ''
Check (LogSays 'pace:' 'pace: Still') 'pausing from the menu holds the sky still'
Menu $pause ''
Check (LogSays 'pace:' 'pace: Full') 'and unpausing starts it again'

Menu 's' ''
Start-Sleep 1
$entry = (Get-ItemProperty $run -ErrorAction SilentlyContinue).'WX-DynamicDesktop'
Check ($entry -eq "`"$Exe`"") "start with Windows is registered: $entry"
Menu 's' ''
Start-Sleep 1
Check (-not (Get-ItemProperty $run).'WX-DynamicDesktop') 'and unregistered'

Menu 'o {DOWN} {ENTER}' ''
Check (Setting 'unplugged = slower') 'the battery choice is saved'

# Picking a city.
Menu '{DOWN} {RIGHT} {DOWN} {ENTER}' ''
Start-Sleep 1
[System.Windows.Forms.SendKeys]::SendWait('Leeds')  # the search can be slow
Start-Sleep 12
Shot 'city-light'
[System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
Start-Sleep 1
if (Test-Path "$folder\settings.txt") { Get-Content "$folder\settings.txt" | Write-Host }
$saved = (Test-Path "$folder\settings.txt") -and (Select-String -Path "$folder\settings.txt" -Pattern '^location = -?[\d.]+, -?[\d.]+, Leeds' -Quiet)
Check ([Desk]::FindWindowW('WXDynamicDesktopCity', 'Choose city') -eq 0) 'the city window closed'
Check $saved 'the picked city is saved'

# Quit, and start again in the dark theme.
Menu 'q' ''
Check ($app.WaitForExit(5000)) 'Quit closes it'
Get-Content $log | Write-Host
Set-ItemProperty $theme AppsUseLightTheme 0
Start-App
Menu '{DOWN} {RIGHT}' 'menu-dark'
[System.Windows.Forms.SendKeys]::SendWait('{DOWN}{DOWN}{ENTER}')
Start-Sleep 1
[System.Windows.Forms.SendKeys]::SendWait('San')
Start-Sleep 4
Check ([Desk]::FindWindowW('WXDynamicDesktopCity', 'Choose city') -ne 0) 'the city window opens again'
Shot 'city-dark'
# Quitting must work with the city window open.
[void][Desk]::PostMessageW((Control), 0x10, 0, 0)
Check ($app.WaitForExit(5000)) 'closes with the city window open'
Check (Setting 'unplugged = slower') 'settings survive a restart'
Set-ItemProperty $theme AppsUseLightTheme 1

Get-Content $log | Write-Host
if (-not $app.HasExited) { $app.Kill() }
if ($failures) { throw ($failures -join '; ') }
Write-Host 'all checks passed'
