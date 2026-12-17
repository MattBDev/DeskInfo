# Opens the settings window (DeskInfo.exe --settings) and the --info window from the published
# single-file DeskInfo.exe, checks they stay up and that the window code (DeskInfo.dll) really
# loaded (when it can't, DeskInfo falls back to Notepad or a message box), records memory, and
# takes screenshots. The window runs in the copy DeskInfo unpacks to %LOCALAPPDATA%\DeskInfo\ui
# (engine/src/unpack.rs), a child of the process started here, and needs the Windows App Runtime
# installed (the workflow installs it).
# Then checks that Insert field lists the fields, and BgInfo's countdown: DeskInfo.exe /timer:N
# shows the window, and when nobody touches it, closes it by itself and draws.
# Usage: pwsh ci/settings-smoke.ps1 -Dir pkg\DeskInfo -Out dir
param([Parameter(Mandatory)] [string] $Dir, [Parameter(Mandatory)] [string] $Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$exe = (Resolve-Path (Join-Path $Dir 'DeskInfo.exe')).Path
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$failed = @()
$rows = @('### Settings window smoke test', '', '| | Window | Detail |', '|---|---|---|')

$ui = Join-Path $env:LOCALAPPDATA 'DeskInfo\ui'
# The process showing the window: the one started, or the unpacked copy it runs.
function WindowProcess($started) {
    $started.Refresh()
    if ($started.MainWindowTitle) { return $started }
    Get-Process DeskInfo -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -like "$ui\*" -and $_.MainWindowTitle } | Select-Object -First 1
}

function Shot([string] $name) {
    # Fails without a desktop to copy from (some remote or service sessions): not a test failure.
    try { ShotOrThrow $name } catch { Write-Host "No screenshot ($name): $($_.Exception.Message)" }
}
function ShotOrThrow([string] $name) {
    $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $bmp = [System.Drawing.Bitmap]::new($b.Width, $b.Height)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($b.Left, $b.Top, 0, 0, $bmp.Size)
    $bmp.Save((Join-Path $Out $name)); $g.Dispose(); $bmp.Dispose()
}

foreach ($case in @(@{ name = 'settings'; args = @('--settings') }, @{ name = 'info'; args = @('--info') })) {
    $started = Start-Process $exe -ArgumentList $case.args -PassThru
    # Wait for the window's title (a cold start, with nothing cached yet, can take a while), then
    # give it a few seconds to settle before measuring.
    $clock = [System.Diagnostics.Stopwatch]::StartNew()
    do { Start-Sleep -Milliseconds 250; $p = WindowProcess $started } until ($started.HasExited -or $p -or $clock.Elapsed.TotalSeconds -ge 45)
    $shown = [math]::Round($clock.Elapsed.TotalSeconds, 1)
    if (-not $p) { $p = $started }
    if (-not $p.HasExited) { Start-Sleep -Seconds 8; $p.Refresh() }
    if ($p.HasExited) {
        $rows += "| ❌ | $($case.name) | exited with $($p.ExitCode) |"; $failed += $case.name
        $log = Join-Path $env:LOCALAPPDATA 'DeskInfo\deskinfo.log'
        if (Test-Path $log) { $rows += "| | | $((Get-Content $log -Tail 5) -join '<br>') |" }
        continue
    }
    $title = $p.MainWindowTitle
    $dll = @($p.Modules | Where-Object { $_.ModuleName -eq 'DeskInfo.dll' }).Count -gt 0
    $priv = [math]::Round($p.PrivateMemorySize64 / 1MB, 1)
    $ws = [math]::Round($p.WorkingSet64 / 1MB, 1)
    Shot "$($case.name).png"
    $rows += "| $(if ($title -and $dll) { '✅' } else { '❌' }) | $($case.name) | title '$title' after $shown s, DeskInfo.dll loaded: $dll, private $priv MB, working set $ws MB, threads $($p.Threads.Count) |"
    if (-not $title) { $failed += "$($case.name) has no window" }
    if (-not $dll) { $failed += "$($case.name) didn't load DeskInfo.dll" }
    $p.Kill(); $p.WaitForExit(5000) | Out-Null
    if (-not $started.HasExited) { $started.WaitForExit(5000) | Out-Null }
}
# Insert field: the flyout lists every field the engine knows before anything is typed, and
# narrows as you type. (It once showed nothing: an AutoSuggestBox's pop-up inside a flyout.)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$A = [Windows.Automation.AutomationElement]
function ById($root, $id) { $root.FindFirst([Windows.Automation.TreeScope]::Descendants, [Windows.Automation.PropertyCondition]::new($A::AutomationIdProperty, $id)) }
function ListItems($list) { @($list.FindAll([Windows.Automation.TreeScope]::Children, [Windows.Automation.PropertyCondition]::new($A::ControlTypeProperty, [Windows.Automation.ControlType]::ListItem))) }
$started = Start-Process $exe -ArgumentList '--settings' -PassThru
$clock = [System.Diagnostics.Stopwatch]::StartNew()
do { Start-Sleep -Milliseconds 250; $w = WindowProcess $started } until ($started.HasExited -or $w -or $clock.Elapsed.TotalSeconds -ge 45)
$all = 0; $ip = 0; $detail = 'no window'
if ($w) {
    try {
        Start-Sleep -Seconds 5 # the window asks DeskInfo.exe for the fields after it opens
        $root = $A::FromHandle($w.MainWindowHandle)
        $button = ById $root 'InsertField'
        if (-not $button) { # in the toolbar's "More options" menu when the window is narrow
            (ById $root 'MoreButton').GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke(); Start-Sleep -Seconds 1
            $button = ById $root 'InsertField'
        }
        $button.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke(); Start-Sleep -Seconds 2
        $list = ById $root 'FieldList'
        $all = if ($list) { (ListItems $list).Count } else { 0 }
        Shot 'insert-field.png'
        (ById $root 'FieldSearch').GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue('ip'); Start-Sleep -Seconds 1
        $ip = if ($list) { (ListItems $list).Count } else { 0 }
        $detail = "fields listed with nothing typed: $all, after typing 'ip': $ip"
    }
    catch { $detail = "UI Automation failed: $($_.Exception.Message)" }
    $w.Kill(); $w.WaitForExit(5000) | Out-Null
}
if (-not $started.HasExited) { $started.WaitForExit(5000) | Out-Null }
$ok = $all -ge 20 -and $ip -ge 1 -and $ip -lt $all
$rows += "| $(if ($ok) { '✅' } else { '❌' }) | insert field | $detail |"
if (-not $ok) { $failed += 'insert field' }

# BgInfo's countdown: the window opens, nobody touches it, it closes by itself and DeskInfo draws.
$rendered = Join-Path $env:LOCALAPPDATA 'DeskInfo\rendered'
$before = Get-Date
$p = Start-Process $exe -ArgumentList '/timer:5' -PassThru
$clock = [System.Diagnostics.Stopwatch]::StartNew()
do { Start-Sleep -Milliseconds 250; $w = WindowProcess $p } until ($p.HasExited -or $w -or $clock.Elapsed.TotalSeconds -ge 45)
$title = if ($w) { $w.MainWindowTitle } else { '' }
Start-Sleep -Seconds 1; Shot 'countdown.png'
$closed = $p.WaitForExit(30000)
$drawn = @(Get-ChildItem "$rendered\*.png" -ErrorAction SilentlyContinue | Where-Object LastWriteTime -gt $before).Count
$ok = $title -and $closed -and $p.ExitCode -eq 0 -and $drawn -ge 1
$rows += "| $(if ($ok) { '✅' } else { '❌' }) | countdown (/timer:5) | title '$title', closed by itself: $closed, exit $(if ($closed) { $p.ExitCode }), images drawn: $drawn |"
if (-not $ok) { $failed += 'countdown'; if (-not $closed) { $p.Kill(); if ($w -and -not $w.HasExited) { $w.Kill() } } }

if ($env:GITHUB_STEP_SUMMARY) { $rows -join "`n" | Out-File -Append -Encoding utf8 $env:GITHUB_STEP_SUMMARY }
$rows -join "`n" | Out-File -Encoding utf8 (Join-Path $Out 'summary.md')
$rows | ForEach-Object { Write-Host $_ }
if ($failed) { throw "Failed: $($failed -join ', ')" }
