param([string]$Exe, [string]$Build)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Invoke-WebRequest 'https://update.code.visualstudio.com/latest/win32-x64-user/stable' -OutFile $env:TEMP\code.exe
Start-Process $env:TEMP\code.exe '/VERYSILENT /NORESTART /MERGETASKS=!runcode' -Wait
Invoke-WebRequest 'https://discord.com/api/downloads/distributions/app/installers/latest?channel=stable&platform=win&arch=x64' -OutFile $env:TEMP\DiscordSetup.exe
Start-Process $env:TEMP\DiscordSetup.exe '-s'
for ($i = 0; $i -lt 60 -and -not (Get-StartApps | Where-Object Name -eq 'Discord'); $i++) { Start-Sleep 2 }
Start-Sleep 5
Get-Process Discord, Update, Code -ErrorAction SilentlyContinue | Stop-Process -Force
$apps = Get-StartApps
$apps | Format-Table -AutoSize | Out-String -Width 250 | Write-Host
$shell = New-Object -ComObject WScript.Shell
Get-ChildItem "$env:APPDATA\Microsoft\Windows\Start Menu" -Recurse -Filter *.lnk | ForEach-Object {
    $l = $shell.CreateShortcut($_.FullName); Write-Host "LNK $($_.Name) -> $($l.TargetPath) | $($l.Arguments)" }
$cfg = "[shell]`nlanguage = `"en`"`n"
foreach ($n in 'File Explorer', 'Visual Studio Code', 'Discord') {
    $a = $apps | Where-Object Name -eq $n | Select-Object -First 1
    if (-not $a) { Write-Host "MISSING $n"; continue }
    Write-Host "PIN $n = $($a.AppID)"
    $cfg += "[[pinned]]`npath = 'shell:AppsFolder\$($a.AppID)'`nname = `"$n`"`n"
}
New-Item -ItemType Directory -Force "$env:APPDATA\Lunar" | Out-Null
Set-Content "$env:APPDATA\Lunar\config.toml" $cfg -Encoding utf8NoBOM
function Shot([string]$name) {
    $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $bmp = New-Object System.Drawing.Bitmap $b.Width, 170
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($b.Left, $b.Bottom - 170, 0, 0, $bmp.Size)
    $ms = New-Object IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    Write-Host "SHOT-BEGIN $Build-$name"
    $s = [Convert]::ToBase64String($ms.ToArray())
    for ($i = 0; $i -lt $s.Length; $i += 8000) { Write-Host $s.Substring($i, [Math]::Min(8000, $s.Length - $i)) }
    Write-Host "SHOT-END"
}
(New-Object -ComObject Shell.Application).MinimizeAll()
$p = Start-Process $Exe -PassThru
Start-Sleep 12
Shot 'closed'
foreach ($n in 'File Explorer', 'Visual Studio Code', 'Discord') {
    $a = $apps | Where-Object Name -eq $n | Select-Object -First 1
    if ($a) { Start-Process "shell:AppsFolder\$($a.AppID)" }
}
Start-Sleep 25
Add-Type -Namespace Native -Name Win -MemberDefinition '[DllImport("user32.dll")] public static extern bool ShowWindowAsync(System.IntPtr h, int cmd);'
Get-Process Code, Discord, explorer -ErrorAction SilentlyContinue | Where-Object MainWindowHandle -ne 0 | ForEach-Object { [Native.Win]::ShowWindowAsync($_.MainWindowHandle, 6) | Out-Null }
Start-Sleep 4
Get-Process | Where-Object MainWindowTitle | ForEach-Object { Write-Host "WIN $($_.Path) | $($_.MainWindowTitle)" }
Shot 'open'
Get-Content "$env:LOCALAPPDATA\Lunar\logs\ui.log" | Select-String 'dock|ERROR|WARN|panic' | ForEach-Object { Write-Host "LOG $_" }
if ($p.HasExited) { throw "lunar-ui exited: $($p.ExitCode)" }
Stop-Process -Id $p.Id -Force
if ($Build -eq 'after') {
    $extra = Get-Content "$env:LOCALAPPDATA\Lunar\logs\ui.log" | Select-String '(Code|Discord|explorer)\.exe is open and not pinned'
    if ($extra) { throw "second icon: $extra" }
}
