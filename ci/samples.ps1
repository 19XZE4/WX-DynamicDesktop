# Draws every line of samples.txt and prints the pictures into the job log.
param([string]$Exe)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$failed = 0
$middle = @{}
foreach ($line in Get-Content "$PSScriptRoot/samples.txt") {
    if (-not $line.Trim() -or $line.StartsWith('#')) { continue }
    $name, $keys = -split $line
    $bmp = "$env:TEMP\$name.bmp"
    $all = @('--render', $bmp, 'width=1280', 'height=720') + $keys
    $p = Start-Process $Exe -ArgumentList $all -Wait -PassThru -NoNewWindow
    if ($p.ExitCode -ne 0) { Write-Host "$name failed: exit $($p.ExitCode)"; $failed++; continue }
    $image = [System.Drawing.Image]::FromFile($bmp)
    $middle[$name] = $image.GetPixel(640, 300)
    $small = New-Object System.Drawing.Bitmap $image, 960, 540
    $ms = New-Object System.IO.MemoryStream
    $small.Save($ms, [System.Drawing.Imaging.ImageFormat]::Jpeg)
    Write-Host "SHOT $name $([Convert]::ToBase64String($ms.ToArray()))"
    $image.Dispose(); $small.Dispose()
}
# Clouds, sky and weather are separate passes; this catches one going missing.
foreach ($name in 'overcast', 'fog', 'night') {
    if ($middle[$name].ToArgb() -eq $middle['noon'].ToArgb()) { Write-Host "$name looks the same as noon"; $failed++ }
}
if ($failed) { throw "$failed sample(s) failed" }
