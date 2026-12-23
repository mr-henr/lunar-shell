# Runs `lunar-ui --smoke` once per scenario (theme, language, dock side),
# captures the screen after each step and checks the result. Used by the
# smoke job in ci.yml.
#
# Screenshots are saved as JPEG under logs\shots (uploaded as an artifact)
# and also printed to the job log as base64 between SHOT-BEGIN and SHOT-END
# markers, so they can be read back from the log alone.

param(
    [string]$Exe = 'target/release/lunar-ui.exe',
    [int]$Seconds = 45,
    [string[]]$Scenarios = @('dark-en', 'light-pt', 'left-pt', 'bismuth-pt', 'luar-pt', 'eclipse-pt', 'explorer-late',
        'island-classic', 'island-luar', 'island-eclipse')
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -Namespace Native -Name User32 -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern System.IntPtr FindWindow(string cls, string title);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(System.IntPtr hwnd);
[DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint action, uint param, System.IntPtr value, uint flags);
'@

$logs = Join-Path $env:LOCALAPPDATA 'Lunar\logs'
$shots = Join-Path $logs 'shots'
New-Item -ItemType Directory -Force -Path $shots | Out-Null
$cfgDir = Join-Path $env:APPDATA 'Lunar'
New-Item -ItemType Directory -Force -Path $cfgDir | Out-Null
$log = Join-Path $logs 'ui.log'
$summary = @()

# Windows asks about the location (for the weather) in a dialog over
# everything, which would cover the captures.
foreach ($hive in 'HKCU:', 'HKLM:') {
    $consent = "$hive\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\location"
    foreach ($path in $consent, "$consent\NonPackaged") {
        New-Item -Force -Path $path -ErrorAction SilentlyContinue | Out-Null
        Set-ItemProperty -Path $path -Name Value -Value Deny -ErrorAction SilentlyContinue
    }
}

# What each scenario changes: Windows app mode and Lunar's config.toml.
$setup = @{
    'dark-en'  = @{ Light = 0; Config = "[shell]`nlanguage = `"en`"`n" }
    'light-pt' = @{ Light = 1; Config = "[shell]`nlanguage = `"pt-BR`"`n[theme]`nfollow_windows = true`n[dock]`nlayout = `"windows10-centered`"`nmode = `"attached`"`nhighlight = `"windows`"`n[wallpaper]`nenabled = true`nstyle = `"aurora`"`n" }
    # Lunar started before Explorer, as at sign-in: the top bar must still
    # reserve its space and the Windows taskbar must end up hidden.
    'explorer-late' = @{ Light = 0; Config = "[shell]`nlanguage = `"en`"`n"; ExplorerLate = $true }
    'bismuth-pt' = @{ Light = 0; Config = "[shell]`nlanguage = `"pt-BR`"`n[start]`nstyle = `"bismuth`"`ntint = `"#7A121A`"`ntint_opacity = 0.6`n[dock]`nindicator = `"line`"`nhighlight = `"none`"`n" }
    # The lunar looks, each with its own wallpaper.
    # Windows Server has animations off: this one turns them on, as on most PCs.
    'luar-pt'  = @{ Light = 1; Animate = $true; Config = "[shell]`nlanguage = `"pt-BR`"`n[theme]`nlook = `"luar`"`n[start]`nstyle = `"phases`"`n[wallpaper]`nenabled = true`nstyle = `"moon`"`n" }
    'eclipse-pt' = @{ Light = 0; Config = "[shell]`nlanguage = `"pt-BR`"`n[theme]`nlook = `"eclipse`"`naccent = `"#FF6B4A`"`n[start]`nstyle = `"phases`"`n[wallpaper]`nenabled = true`nstyle = `"eclipse`"`n" }
    # The clock in the middle of the bar, with the island around it: a song,
    # the volume, notices, the charger and a stopwatch, in each look.
    'island-classic' = @{ Light = 0; Music = $true; Config = "[shell]`nlanguage = `"en`"`n[topbar]`ncenter = [`"clock`"]`nright = [`"battery`", `"quick`", `"notifications`"]`n" }
    'island-luar' = @{ Light = 0; Music = $true; Animate = $true; Config = "[shell]`nlanguage = `"pt-BR`"`n[theme]`nlook = `"luar`"`n[topbar]`ncenter = [`"clock`"]`nright = [`"battery`", `"quick`", `"notifications`"]`n[wallpaper]`nenabled = true`nstyle = `"moon`"`n" }
    'island-eclipse' = @{ Light = 0; Music = $true; Config = "[shell]`nlanguage = `"pt-BR`"`n[theme]`nlook = `"eclipse`"`n[topbar]`ncenter = [`"clock`"]`nright = [`"battery`", `"quick`", `"notifications`"]`n[wallpaper]`nenabled = true`nstyle = `"eclipse`"`n" }
    'left-pt'  = @{ Light = 0; Config = "[shell]`nlanguage = `"pt-BR`"`n[theme]`nfollow_windows = true`n[start]`nstyle = `"phases`"`n[dock]`nposition = `"left`"`n[topbar]`nleft = [`"clock`", `"disk`"]`nright = [`"stats`", `"clipboard`", `"tray`", `"quick`", `"notifications`"]`n" }
}

# Steps worth a picture, and the name of the shot.
$wanted = [ordered]@{
    'ShowLauncher' = '2-launcher'
    'ShowSettings' = '3-settings'
    'ShowControls' = '4-controls'
    'ShowWidgets'  = '5-widgets'
    'SetUpWidgets' = '5b-widgets-tabs'
    'Notify'       = '6-island'
    'ShowStart'    = '6b-start'
    'StartAllApps' = '6c-start-all'
    'NotifyPairing' = '6d-pairing-notice'
    'ShowPairing'  = '6e-pairing-search'
    'PlugIn'       = '6f-battery-charging'
    'BatteryLow'   = '6g-battery-low'
    'ShowPower'    = '6h-power-menu'
    'PowerPicked'  = '6i-power-mode'
    'MusicNames'   = '8a-music-names'
    'MusicPlaying' = '8b-music'
    'MusicVolume'  = '8c-music-volume'
    'MusicCard'    = '8d-music-card'
    'MusicNotice'  = '8e-music-notice'
    'MusicPaused'  = '8f-music-paused'
    'MusicLive'    = '8g-music-live'
    'StopwatchOn'  = '8h-stopwatch'
    'ShowSwitcher' = '6j-switcher'
    'StartIdle'    = '7-idle'
}

function Save-Screen([string]$name) {
    $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($b.Left, $b.Top, 0, 0, $bmp.Size)
    $g.Dispose()
    $codec = [System.Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object { $_.MimeType -eq 'image/jpeg' }
    $params = New-Object System.Drawing.Imaging.EncoderParameters 1
    $params.Param[0] = New-Object System.Drawing.Imaging.EncoderParameter ([System.Drawing.Imaging.Encoder]::Quality), 85L
    $bmp.Save((Join-Path $shots "$name.jpg"), $codec, $params)
    $bmp.Dispose()
    Write-Host "captured $name ($($b.Width)x$($b.Height))"
}

# Whether the moon in the bar differs between two captures. The one in the
# island also moves during its sweep, so it would not tell.
function Test-Changed([string]$before, [string]$after) {
    $a = New-Object System.Drawing.Bitmap (Join-Path $shots "$before.jpg")
    $b = New-Object System.Drawing.Bitmap (Join-Path $shots "$after.jpg")
    $changed = 0
    $left = $a.Width - 160
    foreach ($x in $left..($left + 28)) {
        foreach ($y in 2..29) {
            $p, $q = $a.GetPixel($x, $y), $b.GetPixel($x, $y)
            if ([Math]::Abs($p.R - $q.R) + [Math]::Abs($p.G - $q.G) + [Math]::Abs($p.B - $q.B) -gt 90) { $changed++ }
        }
    }
    $a.Dispose(); $b.Dispose()
    Write-Host "$before -> $after`: $changed pixels of the moon changed"
    $changed -ge 4
}

# What a screen reader finds in one of Lunar's windows: the named buttons,
# switches and options, counted by kind.
function Test-Reader([string]$class) {
    $hwnd = [Native.User32]::FindWindow($class, [NullString]::Value)
    if ($hwnd -eq [IntPtr]::Zero) { throw "$class`: window not found" }
    $root = [System.Windows.Automation.AutomationElement]::FromHandle($hwnd)
    $all = $root.FindAll([System.Windows.Automation.TreeScope]::Children, [System.Windows.Automation.Condition]::TrueCondition)
    $named = @($all | Where-Object { $_.Current.Name -and $_.Current.BoundingRectangle.Width -gt 0 })
    $kinds = $named | Group-Object { $_.Current.ControlType.ProgrammaticName } | ForEach-Object { "$($_.Name)=$($_.Count)" }
    $line = "screen reader: $class name='$($root.Current.Name)' elements=$($named.Count) $($kinds -join ' ')"
    Write-Host $line
    $named | Select-Object -First 6 | ForEach-Object { Write-Host "  $($_.Current.Name) [$($_.Current.HelpText)] $($_.Current.BoundingRectangle)" }
    $script:summary += $line
    if ($named.Count -lt 2) { throw "$class`: nothing for a screen reader" }
}

function Invoke-Scenario([string]$name) {
    Write-Host "=== scenario $name ==="
    $s = $setup[$name]
    $key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
    New-Item -Force -Path $key -ErrorAction SilentlyContinue | Out-Null
    Set-ItemProperty -Path $key -Name AppsUseLightTheme -Value $s.Light -Type DWord
    Set-ItemProperty -Path $key -Name SystemUsesLightTheme -Value $s.Light -Type DWord
    Set-Content -Path (Join-Path $cfgDir 'config.toml') -Value $s.Config -Encoding utf8NoBOM
    Remove-Item -ErrorAction SilentlyContinue (Join-Path $logs 'smoke.txt')
    $skip = if (Test-Path $log) { (Get-Content $log).Count } else { 0 }

    # SPI_SETCLIENTAREAANIMATION: "Animate controls and elements inside windows".
    if (-not [Native.User32]::SystemParametersInfo(0x1043, 0, [IntPtr][int][bool]$s.Animate, 0)) { throw "$name`: animations not set" }

    # A clean desktop: the runner's console would cover the dock.
    (New-Object -ComObject Shell.Application).MinimizeAll()
    Start-Sleep -Milliseconds 500

    $winlogon = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon'
    if ($s.ExplorerLate) {
        # Stop Explorer and keep Windows from restarting it on its own.
        Set-ItemProperty -Path $winlogon -Name AutoRestartShell -Value 0 -Type DWord
        Stop-Process -Name explorer -Force -ErrorAction SilentlyContinue
        Start-Sleep -Seconds 2
    }
    $arguments = @('--smoke', "$Seconds") + @(if ($s.Music) { '--music' })
    $p = Start-Process $Exe -ArgumentList $arguments -PassThru
    $null = $p.Handle
    Start-Sleep -Seconds 1
    Save-Screen "$name-1-start"
    if ($s.ExplorerLate) {
        Start-Sleep -Seconds 2
        Start-Process explorer.exe
        Set-ItemProperty -Path $winlogon -Name AutoRestartShell -Value 1 -Type DWord
        # Lunar leaves the taskbar alone for 10 s while Explorer sets up.
        Start-Sleep -Seconds 15
        $top = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea.Top
        $tray = [Native.User32]::FindWindow('Shell_TrayWnd', $null)
        $trayVisible = $tray -ne [IntPtr]::Zero -and [Native.User32]::IsWindowVisible($tray)
        Save-Screen "$name-2-after-explorer"
        $line = "explorer started after Lunar: work_area_top=$top taskbar_visible=$trayVisible"
        Write-Host $line
        $script:summary += $line
        if ($top -le 0) { $p.Kill(); throw "$name`: the top bar did not reserve its space after Explorer started" }
        if ($trayVisible) { $p.Kill(); throw "$name`: the Windows taskbar is visible after Explorer started" }
    }

    $seen = @{}
    $started = Get-Date
    $wallMeasured = $false
    $deadline = (Get-Date).AddSeconds(180)
    while (-not $p.HasExited) {
        if ((Get-Date) -gt $deadline) { $p.Kill(); throw "$name`: smoke run timed out" }
        if (Test-Path $log) {
            foreach ($line in (Get-Content $log | Select-Object -Skip $skip)) {
                if ($line -match 'smoke step: (\w+)') {
                    $step = $Matches[1]
                    if ($wanted.Contains($step) -and -not $seen.ContainsKey($step)) {
                        $seen[$step] = $true
                        # Let the open animation finish.
                        Start-Sleep -Milliseconds 800
                        Save-Screen "$name-$($wanted[$step])"
                        if ($step -eq 'PlugIn') {
                            # The satellite goes around while charging.
                            Start-Sleep -Milliseconds 1900
                            Save-Screen "$name-6f2-battery-orbit"
                            if ($s.Animate -and -not $s.Music -and -not (Test-Changed "$name-6f-battery-charging" "$name-6f2-battery-orbit")) {
                                $p.Kill(); throw "$name`: the satellite stands still while charging"
                            }
                        }
                        if ($step -eq 'ShowSettings') {
                            try {
                                Test-Reader 'LunarShell.Dock'
                                Test-Reader 'LunarShell.Settings'
                            } catch { $p.Kill(); throw }
                            # Tab goes to the page's first option.
                            [System.Windows.Forms.SendKeys]::SendWait('{TAB}{TAB}')
                            Start-Sleep -Milliseconds 400
                            Save-Screen "$name-3b-settings-keyboard"
                        }
                        if ($step -eq 'ShowLauncher') {
                            # The launcher has focus: type a query that finds apps and Windows tools.
                            [System.Windows.Forms.SendKeys]::SendWait('disk')
                            Start-Sleep -Milliseconds 900
                            Save-Screen "$name-2b-launcher-query"
                        }
                    }
                }
            }
        }
        if ($name -eq 'light-pt' -and -not $wallMeasured -and ((Get-Date) - $started).TotalSeconds -gt 10) {
            # The live wallpaper runs in its own process: report what it uses.
            $wallMeasured = $true
            $wp = Get-CimInstance Win32_Process -Filter "Name='lunar-ui.exe'" |
                Where-Object { $_.CommandLine -match '--wallpaper' } | Select-Object -First 1
            if ($wp) {
                $proc = Get-Process -Id $wp.ProcessId
                $cpu0 = $proc.TotalProcessorTime.TotalMilliseconds
                Start-Sleep -Seconds 5
                $proc.Refresh()
                $cpu = ($proc.TotalProcessorTime.TotalMilliseconds - $cpu0) / 5000 / [Environment]::ProcessorCount * 100
                $wallLine = 'wallpaper process (aurora): private_mb={0:N1} cpu_percent_of_machine={1:N3}' -f ($proc.PrivateMemorySize64 / 1MB), $cpu
                Write-Host $wallLine
                $script:summary += $wallLine
            }
        }
        Start-Sleep -Milliseconds 150
    }
    $p.WaitForExit()
    if ($name -eq 'light-pt') {
        # It must end by itself with Lunar.
        Start-Sleep -Seconds 4
        $wl = Join-Path $logs 'wallpaper.log'
        if (Test-Path $wl) { Get-Content $wl | Write-Host }
        if (-not $wallMeasured -or -not (Test-Path $wl) -or -not (Select-String -Path $wl -Pattern 'wallpaper process started' -Quiet)) {
            throw "$name`: the wallpaper process did not start"
        }
        if (-not (Select-String -Path $wl -Pattern 'wallpaper process ended' -Quiet)) { throw "$name`: the wallpaper process outlived Lunar" }
    }

    $lines = Get-Content $log | Select-Object -Skip $skip
    $lines
    $report = Join-Path $logs 'smoke.txt'
    if (-not (Test-Path $report)) { throw "$name`: no smoke report" }
    $script:summary += "### $name`n`n``````text`n$(Get-Content -Raw $report)``````"
    if ($lines | Select-String -Pattern 'panic|fatal error' -Quiet) { throw "$name`: errors in the log" }
    if ($p.ExitCode -ne 0) { throw "$name`: exit code $($p.ExitCode)" }
}

try {
    foreach ($name in $Scenarios) { Invoke-Scenario $name }
}
finally {
    foreach ($f in Get-ChildItem $shots -Filter *.jpg | Sort-Object Name) {
        $b64 = [Convert]::ToBase64String([IO.File]::ReadAllBytes($f.FullName))
        Write-Host "SHOT-BEGIN $($f.BaseName)"
        for ($i = 0; $i -lt $b64.Length; $i += 8000) {
            Write-Host $b64.Substring($i, [Math]::Min(8000, $b64.Length - $i))
        }
        Write-Host "SHOT-END $($f.BaseName)"
    }
    if ($env:GITHUB_STEP_SUMMARY -and $summary.Count -gt 0) {
        "## Smoke test (Lunar UI alone)`n`n$($summary -join "`n`n")" | Out-File -Append $env:GITHUB_STEP_SUMMARY
    }
}
