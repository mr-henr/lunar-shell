<#
.SYNOPSIS
  Checks a running Lunar after an install or update: the regressions that
  have reached a real desktop before. Exits 1 when any check fails.

.DESCRIPTION
  Run it about 30 seconds after Lunar starts, as the signed-in user.
    1. lunar.exe and lunar-ui.exe are running.
    2. Maximized windows start below the top bar: the primary screen's
       working area begins at least the bar's height (in physical pixels)
       from its top, when [topbar] enabled and reserve_space are on.
    3. FindWindow("Shell_TrayWnd") and the AppBar calls still reach
       Explorer: the log has "top bar: space reserved".
    4. No crash of lunar or lunar-ui (Application event 1000) since start.
    5. No ERROR or panic line in ui.log since the last start.
    6. The top bar and the dock are shown and not minimized.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\check-install.ps1
#>
[CmdletBinding()]
param(
  [string]$Config = (Join-Path $env:APPDATA 'Lunar\config.toml'),
  [string]$Log = (Join-Path $env:LOCALAPPDATA 'Lunar\logs\ui.log')
)
$failed = 0
function Report([bool]$ok, [string]$what) {
  if ($ok) { Write-Output "PASS  $what" } else { Write-Output "FAIL  $what"; $script:failed++ }
}

Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class LunarCheck {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [StructLayout(LayoutKind.Sequential)] public struct MONITORINFO { public int cbSize; public RECT rcMonitor; public RECT rcWork; public uint dwFlags; }
  [DllImport("user32.dll")] public static extern IntPtr MonitorFromPoint(long pt, uint flags);
  [DllImport("user32.dll")] public static extern bool GetMonitorInfo(IntPtr mon, ref MONITORINFO info);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern uint GetDpiForSystem();
}
'@
[void][LunarCheck]::SetProcessDPIAware()

# 1. Processes.
$lunar = Get-Process lunar -ErrorAction SilentlyContinue
$ui = Get-Process lunar-ui -ErrorAction SilentlyContinue
Report ($null -ne $lunar) 'lunar.exe is running'
Report ($null -ne $ui) 'lunar-ui.exe is running'
$started = if ($ui) { ($ui | Sort-Object StartTime | Select-Object -First 1).StartTime } else { (Get-Date).AddMinutes(-5) }

# 2. Work area below the top bar.
$text = if (Test-Path $Config) { Get-Content $Config -Raw } else { '' }
$section = if ($text -match '(?ms)^\[topbar\](.*?)(^\[|\z)') { $Matches[1] } else { '' }
$enabled = -not ($section -match '(?m)^\s*enabled\s*=\s*false')
$reserve = -not ($section -match '(?m)^\s*reserve_space\s*=\s*false')
$height = if ($section -match '(?m)^\s*height\s*=\s*([0-9.]+)') { [double]$Matches[1] } else { 30.0 }
$info = New-Object LunarCheck+MONITORINFO
$info.cbSize = [Runtime.InteropServices.Marshal]::SizeOf($info)
$mon = [LunarCheck]::MonitorFromPoint(0, 1)
[void][LunarCheck]::GetMonitorInfo($mon, [ref]$info)
if ($enabled -and $reserve) {
  $scale = [LunarCheck]::GetDpiForSystem() / 96.0
  $need = [math]::Round($height * $scale) - 1
  $gap = $info.rcWork.Top - $info.rcMonitor.Top
  Report ($gap -ge $need) "work area starts below the top bar (top $gap px, bar about $([math]::Round($height * $scale)) px)"
} else {
  Write-Output 'SKIP  top bar off or not reserving space'
}

# 2b. The top bar and the dock are on screen, not minimized.
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class LunarWin {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
}
'@
foreach ($cls in @('LunarShell.Dock') + $(if ($enabled) { @('LunarShell.TopBar') } else { @() })) {
  # [NullString]::Value: PowerShell would pass $null as an empty title.
  $h = [LunarWin]::FindWindow($cls, [NullString]::Value)
  $ok = $h -ne [IntPtr]::Zero -and [LunarWin]::IsWindowVisible($h) -and -not [LunarWin]::IsIconic($h)
  Report $ok "$cls is shown and not minimized"
  if ($ok -and $cls -eq 'LunarShell.TopBar') {
    $r = New-Object LunarWin+RECT
    [void][LunarWin]::GetWindowRect($h, [ref]$r)
    $atTop = $r.Top -eq $info.rcMonitor.Top -and $r.Left -eq $info.rcMonitor.Left -and $r.Right -eq $info.rcMonitor.Right
    Report $atTop "top bar spans the top of the screen ($($r.Left),$($r.Top)-$($r.Right),$($r.Bottom))"
  }
}

# 3 and 5. The log since the last start.
if (Test-Path $Log) {
  $lines = Get-Content $Log -Tail 4000
  $start = ($lines | Select-String -Pattern 'Lunar UI .* starting' | Select-Object -Last 1)
  $since = if ($start) { $lines[($start.LineNumber - 1)..($lines.Count - 1)] } else { $lines }
  if ($enabled -and $reserve) {
    Report (($since | Select-String 'top bar: space reserved').Count -gt 0) 'log: top bar space reserved'
  }
  $bad = $since | Select-String -Pattern 'ERROR|panicked'
  Report ($bad.Count -eq 0) "log: no ERROR or panic ($($bad.Count) found)"
} else {
  Report $false "log found at $Log"
}

# 4. Crashes.
$crashes = Get-WinEvent -FilterHashtable @{ LogName = 'Application'; Id = 1000; StartTime = $started.AddSeconds(-5) } -ErrorAction SilentlyContinue |
  Where-Object { $_.Message -match 'lunar' }
Report (@($crashes).Count -eq 0) "no Lunar crash event since start ($(@($crashes).Count) found)"

if ($failed -gt 0) { Write-Output "$failed check(s) failed"; exit 1 }
Write-Output 'all checks passed'
