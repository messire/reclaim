# Neutral demo data for the screenshots.
$root = 'D:\Data'
New-Item -ItemType Directory -Force $root | Out-Null
$rnd = [Random]::new(42)
function Big($path, $mb) { New-Item -ItemType Directory -Force (Split-Path $path) | Out-Null; fsutil file createnew $path ([int64]$mb * 1MB) | Out-Null }
function Small($path, $kb) { New-Item -ItemType Directory -Force (Split-Path $path) | Out-Null; $b = [byte[]]::new($kb * 1KB); $rnd.NextBytes($b); [IO.File]::WriteAllBytes($path, $b) }
$days = 0
function Age($path, $d) { (Get-Item $path).LastWriteTime = (Get-Date).AddDays(-$d) }

Big "$root\Videos\trip-to-montenegro.mp4" 2310; Big "$root\Videos\birthday-2025.mp4" 1640; Big "$root\Videos\drone\coast-4k.mov" 2980
foreach ($i in 1..18) { Big "$root\Videos\clips\clip-$i.mp4" (40 + $i * 7) }
Big "$root\Games\Racing\data\content.pak" 2150; Big "$root\Games\Racing\data\textures.pak" 1330; Big "$root\Games\Racing\racing.exe" 97
foreach ($i in 1..30) { Big "$root\Games\Puzzle\levels\level-$i.dat" (3 + $i) }
Big "$root\Downloads\ubuntu-24.04-desktop-amd64.iso" 2870; Big "$root\Downloads\drivers.zip" 900; Big "$root\Downloads\setup-old.exe" 210
foreach ($i in 1..15) { Small "$root\Downloads\docs\invoice-$i.pdf" (120 + $i * 13) }
Big "$root\Backups\laptop-2024.zip" 1610; Big "$root\Backups\phone-2025.tar" 1130
foreach ($i in 1..40) { Small "$root\Music\Album $([math]::Floor($i/10)+1)\track-$i.flac" (900 + $i * 37) }
foreach ($i in 1..120) { Small "$root\Photos\2025\IMG_$(1000+$i).jpg" (350 + ($i * 53) % 900) }
# Real duplicates: an old copy of some photos and music.
New-Item -ItemType Directory -Force "$root\Backups\photos-old", "$root\Backups\music-copy" | Out-Null
Get-ChildItem "$root\Photos\2025" | Select-Object -First 25 | Copy-Item -Destination "$root\Backups\photos-old"
Get-ChildItem "$root\Music\Album 2" | Copy-Item -Destination "$root\Backups\music-copy"
foreach ($p in 'api','web','tools') { foreach ($i in 1..250) { Small "$root\Projects\$p\src\file$i.cs" (2 + $i % 9) } }
# Ages, so "old" cleanup categories have something to show.
Get-ChildItem $root -Recurse -File | ForEach-Object { $_.LastWriteTime = (Get-Date).AddDays(-($rnd.Next(3, 420))) }
# Some temporary files and a filled Recycle Bin.
foreach ($i in 1..60) { Small "$env:TEMP\demo-cache-$i.tmp" (200 + $i * 11) }
$sh = New-Object -ComObject Shell.Application
foreach ($i in 1..12) { Small "D:\Data\old-$i.log" (300 + $i * 40); }
Add-Type -AssemblyName Microsoft.VisualBasic
Get-ChildItem 'D:\Data\old-*.log' | ForEach-Object { [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile($_.FullName, 'OnlyErrorDialogs', 'SendToRecycleBin') }
"data ready: " + ((Get-ChildItem $root -Recurse -File | Measure-Object Length -Sum).Sum / 1GB).ToString('0.0') + ' GiB'
