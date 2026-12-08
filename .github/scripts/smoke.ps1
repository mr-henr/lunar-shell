# Runs `lunar-ui --smoke`, captures the screen after each step and checks
# the result. Used by the smoke job in ci.yml.
#
# Screenshots are saved as JPEG next to the logs (uploaded as an artifact)
# and also printed to the job log as base64 between SHOT-BEGIN and SHOT-END
# markers, so they can be read back from the log alone.

param(
    [string]$Exe = 'target/release/lunar-ui.exe',
    [int]$Seconds = 45
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms

$logs = Join-Path $env:LOCALAPPDATA 'Lunar\logs'
$shots = Join-Path $logs 'shots'
New-Item -ItemType Directory -Force -Path $shots | Out-Null
$log = Join-Path $logs 'ui.log'
$skip = if (Test-Path $log) { (Get-Content $log).Count } else { 0 }

function Save-Screen([string]$name) {
    $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($b.Left, $b.Top, 0, 0, $bmp.Size)
    $g.Dispose()
    $codec = [System.Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object { $_.MimeType -eq 'image/jpeg' }
    $params = New-Object System.Drawing.Imaging.EncoderParameters 1
    $params.Param[0] = New-Object System.Drawing.Imaging.EncoderParameter ([System.Drawing.Imaging.Encoder]::Quality), 85L
    $path = Join-Path $shots "$name.jpg"
    $bmp.Save($path, $codec, $params)
    $bmp.Dispose()
    Write-Host "captured $name ($($b.Width)x$($b.Height))"
}

# Steps worth a picture, and the name of the shot.
$wanted = @{
    'ShowLauncher' = '2-launcher'
    'ShowSettings' = '3-settings'
    'ShowControls' = '4-controls'
    'ShowWidgets'  = '5-widgets'
    'StartIdle'    = '6-idle'
}

$p = Start-Process $Exe -ArgumentList '--smoke', "$Seconds" -PassThru
$null = $p.Handle
Start-Sleep -Seconds 1
Save-Screen '1-start'

$seen = @{}
$deadline = (Get-Date).AddSeconds(180)
while (-not $p.HasExited) {
    if ((Get-Date) -gt $deadline) { $p.Kill(); throw 'smoke run timed out' }
    if (Test-Path $log) {
        $lines = Get-Content $log | Select-Object -Skip $skip
        foreach ($line in $lines) {
            if ($line -match 'smoke step: (\w+)') {
                $step = $Matches[1]
                if ($wanted.ContainsKey($step) -and -not $seen.ContainsKey($step)) {
                    $seen[$step] = $true
                    # Let the open animation finish.
                    Start-Sleep -Milliseconds 800
                    Save-Screen $wanted[$step]
                }
            }
        }
    }
    Start-Sleep -Milliseconds 150
}
$p.WaitForExit()

Get-Content $log | Select-Object -Skip $skip

foreach ($f in Get-ChildItem $shots -Filter *.jpg | Sort-Object Name) {
    $b64 = [Convert]::ToBase64String([IO.File]::ReadAllBytes($f.FullName))
    Write-Host "SHOT-BEGIN $($f.BaseName)"
    for ($i = 0; $i -lt $b64.Length; $i += 8000) {
        Write-Host $b64.Substring($i, [Math]::Min(8000, $b64.Length - $i))
    }
    Write-Host "SHOT-END $($f.BaseName)"
}

$report = Join-Path $logs 'smoke.txt'
if (-not (Test-Path $report)) { throw 'no smoke report' }
$text = Get-Content -Raw $report
if ($env:GITHUB_STEP_SUMMARY) {
    "## Smoke test (Lunar UI alone)`n`n``````text`n$text``````" | Out-File -Append $env:GITHUB_STEP_SUMMARY
}
if (Select-String -Path $log -Pattern 'panic|fatal error' -Quiet) { throw 'errors in the log' }
if ($p.ExitCode -ne 0) { throw "exit code $($p.ExitCode)" }
