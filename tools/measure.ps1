# Measures a game with and without BrideTemp, then writes the before/after table.
#   Record: powershell -ExecutionPolicy Bypass -File tools\measure.ps1 -Game "game.exe"     (as administrator)
#   Report: powershell -ExecutionPolicy Bypass -File tools\measure.ps1 -Report
# Nothing is sent anywhere: the files stay in the "measurements" folder.
param(
    [string]$Game,
    [switch]$Report,
    [int]$SkipMinutes = 3,
    [string]$Exe = "$PSScriptRoot\..\BrideTemp.exe",
    [string]$PresentMon = "$PSScriptRoot\PresentMon.exe",
    [string]$Folder = "$PSScriptRoot\..\measurements"
)
$ErrorActionPreference = 'Stop'
$inv = [Globalization.CultureInfo]::InvariantCulture
New-Item -ItemType Directory -Force $Folder | Out-Null

function Read-Frames($file) {
    # Returns the frame times in ms, without the first minutes and the last 20 seconds.
    $lines = [IO.File]::ReadAllLines($file)
    if ($lines.Count -lt 100) { throw "Not enough frames in $file" }
    $head = $lines[0].Split(',')
    $t = [Array]::IndexOf($head, 'TimeInSeconds'); $m = [Array]::IndexOf($head, 'msBetweenPresents')
    if ($t -lt 0 -or $m -lt 0) { throw "Unexpected columns in $file" }
    $first = [double]::Parse($lines[1].Split(',')[$t], $inv) + 60 * $SkipMinutes
    $last = [double]::Parse($lines[-1].Split(',')[$t], $inv) - 20
    $ms = New-Object 'Collections.Generic.List[double]'
    for ($i = 1; $i -lt $lines.Count; $i++) {
        $v = $lines[$i].Split(','); $s = [double]::Parse($v[$t], $inv)
        if ($s -gt $first -and $s -lt $last) { $x = [double]::Parse($v[$m], $inv); if ($x -gt 0) { $ms.Add($x) } }
    }
    if ($ms.Count -lt 100) { throw "The game in $file is too short. Play at least 10 minutes." }
    $ms.Sort()
    return , $ms
}

function Get-Numbers($name) {
    $ms = Read-Frames "$Folder\$name-frames.csv"
    $total = ($ms | Measure-Object -Sum).Sum
    $worst = $ms.GetRange($ms.Count - [math]::Ceiling($ms.Count / 100), [math]::Ceiling($ms.Count / 100))
    $rows = @(Import-Csv "$Folder\$name-temperatures.csv")
    $game = @($rows | Where-Object { $_.game -eq '1' })
    if ($game.Count -ge 60) { $rows = $game }
    $from = [math]::Min($SkipMinutes * 60, $rows.Count); $rows = @($rows | Select-Object -Skip $from | Select-Object -SkipLast 20)
    $stat = { param($column)
        $v = @($rows | ForEach-Object { $x = 0.0; if ([double]::TryParse($_.$column, 'Float', $inv, [ref]$x) -and $x -gt 0) { $x } })
        if ($v.Count) { $v | Measure-Object -Average -Maximum }
    }
    $cpu = & $stat 'cpu_temp'; $gpu = & $stat 'gpu_temp'
    $show = { param($x, $unit, $digits = 1) if ($null -eq $x) { 'not readable' } else { [math]::Round($x, $digits).ToString($inv) + $unit } }
    $deg = " $([char]0xB0)C"
    [ordered]@{
        'Minutes counted'             = & $show ($total / 60000) ''
        'Average CPU temperature'     = & $show $cpu.Average $deg
        'Highest CPU temperature'     = & $show $cpu.Maximum $deg
        'Average GPU temperature'     = & $show $gpu.Average $deg
        'Highest GPU temperature'     = & $show $gpu.Maximum $deg
        'Average frame rate'          = & $show (1000 * $ms.Count / $total) ' FPS' 0
        '1 % low'                     = & $show (1000 * $worst.Count / ($worst | Measure-Object -Sum).Sum) ' FPS' 0
        'Frames slower than 50 ms'    = & $show @($ms | Where-Object { $_ -gt 50 }).Count '' 0
        'Slowest frame'               = & $show $ms[$ms.Count - 1] ' ms' 0
    }
}

if ($Report) {
    $runs = @{}
    foreach ($kind in 'without', 'with') {
        $runs[$kind] = @(Get-ChildItem $Folder -Filter "$kind-*-frames.csv" | Sort-Object Name | ForEach-Object { $_.Name -replace '-frames\.csv$' })
    }
    $pairs = [math]::Min($runs.without.Count, $runs.with.Count)
    if (-not $pairs) { throw 'Record at least one game without BrideTemp and one game with it.' }
    $out = @()
    for ($i = 0; $i -lt $pairs; $i++) {
        $a = Get-Numbers $runs.without[$i]; $b = Get-Numbers $runs.with[$i]
        $out += "**Pair $($i + 1)**", '', '| | Without BrideTemp | With BrideTemp |', '|---|---|---|'
        foreach ($k in $a.Keys) { $out += "| $k | $($a[$k]) | $($b[$k]) |" }
        $out += ''
    }
    [IO.File]::WriteAllLines("$((Resolve-Path $Folder).Path)\report.md", $out)
    $out
    Write-Host "Saved in measurements\report.md. Paste it in your pull request." -ForegroundColor Green
    return
}

if (-not $Game) { throw 'Give the game file name, for example: -Game "game.exe"' }
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole('Administrator')
if (-not $admin) { throw 'Open PowerShell as administrator, then try again.' }
foreach ($f in $Exe, $PresentMon) { if (-not (Test-Path $f)) { throw "File not found: $f" } }
$data = "$env:LOCALAPPDATA\BrideTemp"
if (-not (Select-String -Path "$data\config.txt" -Pattern '^\s*log\s*=\s*on\s*$' -Quiet -ErrorAction SilentlyContinue)) {
    throw "Add the line log=on to $data\config.txt, restart BrideTemp if it is running, then try again."
}
$name = [IO.Path]::GetFileNameWithoutExtension($Game)
if (Get-Process $name -ErrorAction SilentlyContinue) { throw 'Close the game first: the measurement must start before it.' }

$running = @(Get-CimInstance Win32_Process -Filter "Name='BrideTemp.exe'" | Where-Object { $_.CommandLine -notmatch '--gpu' })
if ($running | Where-Object { $_.CommandLine -match '--lecture' }) { throw 'Close the read-only BrideTemp window first.' }
$kind = if ($running) { 'with' } else { 'without' }
$base = "$Folder\$kind-$(Get-Date -Format 'yyyyMMdd-HHmm')"
$session = 'BrideTempMeasure'
$reader = $null
# Without BrideTemp, its read-only mode still writes the temperatures. It changes nothing.
if ($kind -eq 'without') { $reader = Start-Process $Exe '--lecture' -WindowStyle Minimized -PassThru }
try {
    $options = "--process_name `"$Game`" --output_file `"$base-frames.csv`" --v1_metrics --no_track_input --no_console_stats --session_name $session --stop_existing_session"
    $capture = Start-Process $PresentMon $options -NoNewWindow -PassThru
    Write-Host "Measuring $($kind.ToUpper()) BrideTemp. Start your game now, and leave this window open." -ForegroundColor Cyan
    while (-not (Get-Process $name -ErrorAction SilentlyContinue)) {
        if ($capture.HasExited) { throw 'PresentMon stopped. Read its message above.' }
        Start-Sleep 1
    }
    $journal = "$data\journal.csv"
    if (-not (Test-Path $journal)) { throw 'No journal.csv: check log=on, then restart BrideTemp.' }
    $before = @(Get-Content $journal).Count
    Write-Host 'Game found. The measurement stops when you close it.' -ForegroundColor Green
    while (Get-Process $name -ErrorAction SilentlyContinue) { Start-Sleep 2 }
    & $PresentMon --session_name $session --terminate_existing_session | Out-Null
    if (-not $capture.WaitForExit(15000)) { $capture.Kill() }
    $lines = @(Get-Content $journal)
    if ($lines.Count -le $before) { throw 'BrideTemp wrote no temperature: did it stop or restart during the game?' }
    @($lines[0]) + $lines[$before..($lines.Count - 1)] | Set-Content "$base-temperatures.csv" -Encoding ascii
    if (-not (Test-Path "$base-frames.csv")) { throw 'PresentMon saw no frame. Check the game file name.' }
    Write-Host "Saved: $kind BrideTemp." -ForegroundColor Green
} finally {
    if ($reader) { Stop-Process -Id $reader.Id -ErrorAction SilentlyContinue }
    if ($capture -and -not $capture.HasExited) { & $PresentMon --session_name $session --terminate_existing_session | Out-Null }
}
