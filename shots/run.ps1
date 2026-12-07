$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\lib.ps1"
& "$PSScriptRoot\data.ps1"
Hide-Taskbar
# Neutral helper apps so the process list is not only the build runner.
Start-Process notepad; Start-Process 'C:\Program Files\Google\Chrome\Application\chrome.exe' -ArgumentList 'about:blank'; Start-Process 'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe' -ArgumentList 'about:blank'; Start-Process 'C:\Program Files\Mozilla Firefox\firefox.exe' -ArgumentList 'about:blank' -ErrorAction SilentlyContinue; Start-Sleep 8
$p = Start-Process -FilePath "$PWD\target\release\reclaim.exe" -PassThru
Start-Sleep 6
$h = [IntPtr]::Zero
for ($k = 0; $k -lt 20 -and $h -eq [IntPtr]::Zero; $k++) { $h = [W]::FindByTitle('Reclaim'); Start-Sleep 1 }
if ($h -eq [IntPtr]::Zero) { throw 'no Reclaim window' }
[W]::Fit($h, 1024, 768)
[W]::SetForegroundWindow($h) | Out-Null
Start-Sleep 2
$steps = Get-Content "$PSScriptRoot\steps.json" -Raw | ConvertFrom-Json
Run-Steps $steps
[W]::Shot((Join-Path $Out 'zz-last.png'), 1024, 768)
