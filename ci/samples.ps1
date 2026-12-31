# Draws every line of samples.txt and prints the pictures into the job log.
param([string]$Exe)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$failed = 0
foreach ($line in Get-Content "$PSScriptRoot/samples.txt") {
    if (-not $line.Trim() -or $line.StartsWith('#')) { continue }
    $name, $keys = -split $line
    $bmp = "$env:TEMP\$name.bmp"
    $all = @('--render', $bmp, 'width=1280', 'height=720') + $keys
    $p = Start-Process $Exe -ArgumentList $all -Wait -PassThru -NoNewWindow
    if ($p.ExitCode -ne 0) { Write-Host "$name failed: exit $($p.ExitCode)"; $failed++; continue }
    $image = [System.Drawing.Image]::FromFile($bmp)
    $small = New-Object System.Drawing.Bitmap $image, 960, 540
    $ms = New-Object System.IO.MemoryStream
    $small.Save($ms, [System.Drawing.Imaging.ImageFormat]::Jpeg)
    Write-Host "SHOT $name $([Convert]::ToBase64String($ms.ToArray()))"
    $image.Dispose(); $small.Dispose()
}
if ($failed) { throw "$failed sample(s) failed" }
