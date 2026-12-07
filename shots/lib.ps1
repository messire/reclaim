Add-Type -Path "$PSScriptRoot\Win.cs" -ReferencedAssemblies System.Drawing
Add-Type -AssemblyName System.Windows.Forms
$Out = Join-Path $PSScriptRoot 'out'; New-Item -ItemType Directory -Force $Out | Out-Null
function Hide-Taskbar { $t=[W]::FindWindow('Shell_TrayWnd',$null); if($t -ne [IntPtr]::Zero){ [W]::ShowWindow($t,0) | Out-Null } }
function Run-Steps($steps) {
  $i = 0
  foreach ($s in $steps) {
    $i++
    if ($s.click) { [W]::Click($s.click[0], $s.click[1], $false, $false) }
    if ($s.dbl)   { [W]::Click($s.dbl[0], $s.dbl[1], $false, $true) }
    if ($s.rclick){ [W]::Click($s.rclick[0], $s.rclick[1], $true, $false) }
    if ($s.move)  { [W]::Move($s.move[0], $s.move[1]) }
    if ($s.type)  { [System.Windows.Forms.SendKeys]::SendWait($s.type) }
    if ($s.wait)  { Start-Sleep -Milliseconds $s.wait } else { Start-Sleep -Milliseconds 700 }
    if ($s.shot)  { [W]::Shot((Join-Path $Out "$($s.shot).png"), 1024, 768); Write-Host "shot $($s.shot)" }
  }
}
