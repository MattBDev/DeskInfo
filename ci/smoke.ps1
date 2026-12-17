# Smoke tests for DeskInfo.exe on a Windows runner.
# Usage: pwsh ci/smoke.ps1 -Exe path\to\DeskInfo.exe -Out artifacts-dir
param(
    [Parameter(Mandatory)] [string] $Exe,
    [Parameter(Mandatory)] [string] $Out,
    [string] $Floor  # minimal windowed process, for comparing memory
)
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path $Exe).Path
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$work = Join-Path $env:RUNNER_TEMP 'deskinfo-smoke'
New-Item -ItemType Directory -Force $work | Out-Null
$failures = [System.Collections.Generic.List[string]]::new()
$summary = [System.Collections.Generic.List[string]]::new()

function Run([string] $arguments, [int] $timeoutSec = 60) {
    $stdout = Join-Path $work 'stdout.txt'
    $p = Start-Process -FilePath $Exe -ArgumentList $arguments -NoNewWindow -PassThru -RedirectStandardOutput $stdout
    if (-not $p.WaitForExit($timeoutSec * 1000)) { $p.Kill(); throw "Timed out: DeskInfo $arguments" }
    $text = if (Test-Path $stdout) { Get-Content $stdout -Raw } else { '' }
    return [pscustomobject]@{ Code = $p.ExitCode; Text = "$text".Trim() }
}
function Check([string] $name, [bool] $ok, [string] $detail = '') {
    if ($ok) { $script:summary.Add("| ✅ | $name | $detail |") }
    else { $script:summary.Add("| ❌ | $name | $detail |"); $script:failures.Add($name) }
}

# ---- test inputs
Add-Type -AssemblyName System.Drawing
$img = Join-Path $work 'test-wallpaper.jpg'
$bmp = [System.Drawing.Bitmap]::new(1600, 900)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$brush = [System.Drawing.Drawing2D.LinearGradientBrush]::new([System.Drawing.Point]::new(0, 0), [System.Drawing.Point]::new(1600, 900), [System.Drawing.Color]::FromArgb(255, 30, 80, 160), [System.Drawing.Color]::FromArgb(255, 220, 120, 60))
$g.FillRectangle($brush, 0, 0, 1600, 900)
$pen = [System.Drawing.Pen]::new([System.Drawing.Color]::White, 6)
$g.DrawEllipse($pen, 600, 250, 400, 400)
$g.DrawRectangle($pen, 3, 3, 1594, 894)
$g.Dispose(); $bmp.Save($img, [System.Drawing.Imaging.ImageFormat]::Jpeg); $bmp.Dispose()
$env:DESKINFO_TEST_IMAGE = $img
$env:DESKINFO_TEST_VALUE = 'hello from an environment variable'
$txt = Join-Path $work 'asset.txt'; Set-Content $txt 'Asset tag 12345'
$env:DESKINFO_TEST_TEXT = $txt
$ps1 = Join-Path $work 'script.ps1'; Set-Content $ps1 'Write-Output "Script says hi"'
$env:DESKINFO_TEST_SCRIPT = $ps1

# ---- CLI
$r = Run '--version'
Check 'version' ($r.Code -eq 0 -and $r.Text -match '^DeskInfo 2\.') $r.Text

$r = Run '--tokens --json'
$tok = $r.Text | ConvertFrom-Json
Check 'tokens --json' ($tok.tokens.name -contains 'DhcpServer' -and $tok.custom.Count -ge 8) "$($tok.tokens.Count) built-in, $($tok.custom.Count) custom"

$r = Run "--info-json --config `"$PSScriptRoot\previews\02-bottomcenter-styles.json`""
$info = $r.Text | ConvertFrom-Json
Set-Content (Join-Path $Out 'info.json') $r.Text
$get = { param($l) ($info.rows | Where-Object label -eq $l | Select-Object -First 1).value }
Check 'info-json title' ($info.title -eq $env:COMPUTERNAME) $info.title
Check 'env token' ((& $get 'Custom env') -eq $env:DESKINFO_TEST_VALUE) (& $get 'Custom env')
Check 'file token' ((& $get 'Custom file') -eq 'Asset tag 12345') (& $get 'Custom file')
Check 'script token' ((& $get 'Script') -eq 'Script says hi') (& $get 'Script')
Check 'wmiq token' ((& $get 'WMI query') -match 'Windows') (& $get 'WMI query')
Check 'unknown token visible' ((& $get 'Unknown') -eq '{NoSuchToken}') (& $get 'Unknown')
Check 'maxValues' (-not ((& $get 'IP') -match "`n")) (& $get 'IP')
Check 'separator/spacer rows' (($info.rows.type -contains 'Separator') -and ($info.rows.type -contains 'Spacer')) ''
foreach ($t in 'IPv4', 'DNS', 'Gateway', 'MAC', 'CPU', 'Memory', 'Disks', 'OS', 'OSVersion', 'BootTime', 'Uptime', 'Serial', 'Manufacturer', 'Model', 'MachineDomain', 'SystemType', 'NetworkCard', 'NetworkSpeed', 'NetworkType', 'DhcpServer', 'Volumes') {
    $cfg = Join-Path $work "tok-$t.json"
    Set-Content $cfg ('{"title":"","hideEmptyLines":false,"lines":[{"label":"x","value":"{' + $t + '}"}]}')
    $v = ((Run "--info-json --config `"$cfg`"").Text | ConvertFrom-Json).rows[0].value
    $summary.Add("| ℹ️ | ``{$t}`` | $($v -replace "`n", '<br>') |")
}

$r = Run '--fonts'
Check 'fonts' ($r.Text -split "`r?`n" -contains 'Segoe UI') "$(($r.Text -split "`r?`n").Count) families"

# ---- previews (synthetic displays, so they don't depend on the runner's screen)
$previews = Join-Path $Out 'previews'
New-Item -ItemType Directory -Force $previews | Out-Null
foreach ($cfg in Get-ChildItem "$PSScriptRoot\previews\*.json") {
    foreach ($size in @(@{ s = '1920x1080'; d = 96 }, @{ s = '3840x2160'; d = 144 })) {
        $png = Join-Path $previews "$($cfg.BaseName)-$($size.s)@$($size.d).png"
        $r = Run "--preview --out `"$png`" --size $($size.s) --dpi $($size.d) --config `"$($cfg.FullName)`""
        $ok = $r.Code -eq 0 -and (Test-Path $png) -and (Get-Item $png).Length -gt 20000
        Check "preview $($cfg.BaseName) $($size.s)@$($size.d)" $ok ''
    }
}

# ---- pictures in the panel: a picture on its own line (relative path, PNG with transparency)
# and one inside a text line (a BMP with a white background made see-through), with a shadow.
$picDir = Join-Path $work 'pictures'
New-Item -ItemType Directory -Force $picDir | Out-Null
$logo = [System.Drawing.Bitmap]::new(400, 200)
$g = [System.Drawing.Graphics]::FromImage($logo)
$g.Clear([System.Drawing.Color]::Transparent)
$g.FillEllipse([System.Drawing.Brushes]::Gold, 10, 10, 380, 180)
$g.DrawString('LOGO', [System.Drawing.Font]::new('Segoe UI', 60), [System.Drawing.Brushes]::Navy, 70, 40)
$g.Dispose(); $logo.Save((Join-Path $picDir 'logo.png'), [System.Drawing.Imaging.ImageFormat]::Png); $logo.Dispose()
$icon = [System.Drawing.Bitmap]::new(64, 64)
$g = [System.Drawing.Graphics]::FromImage($icon)
$g.Clear([System.Drawing.Color]::White)
$g.FillRectangle([System.Drawing.Brushes]::Crimson, 12, 12, 40, 40)
$g.Dispose(); $icon.Save((Join-Path $picDir 'icon.bmp'), [System.Drawing.Imaging.ImageFormat]::Bmp); $icon.Dispose()
$picCfg = Join-Path $picDir 'pictures.json'
$plainCfg = Join-Path $picDir 'plain.json'
Set-Content $picCfg '{"position":"Center","textShadow":true,"panelColor":"#80000000","lines":[{"label":"","value":"{picture:logo.png|width=160}"},{"label":"Computer:","value":"{picture:icon.bmp|width=24|transparent} {ComputerName}"},{"label":"Missing:","value":"{picture:nope.png} still shown"}]}'
Set-Content $plainCfg '{"position":"Center","textShadow":true,"panelColor":"#80000000","lines":[{"label":"Computer:","value":"{ComputerName}"},{"label":"Missing:","value":"still shown"}]}'
$logLines = if (Test-Path "$env:LOCALAPPDATA\DeskInfo\deskinfo.log") { @(Get-Content "$env:LOCALAPPDATA\DeskInfo\deskinfo.log").Count } else { 0 }
foreach ($size in @(@{ s = '1920x1080'; d = 96 }, @{ s = '3840x2160'; d = 144 })) {
    $withPics = Join-Path $previews "pictures-$($size.s)@$($size.d).png"
    $without = Join-Path $work "plain-$($size.s)@$($size.d).png"
    $r1 = Run "--preview --out `"$withPics`" --size $($size.s) --dpi $($size.d) --config `"$picCfg`""
    $r2 = Run "--preview --out `"$without`" --size $($size.s) --dpi $($size.d) --config `"$plainCfg`""
    $drawn = $r1.Code -eq 0 -and $r2.Code -eq 0 -and (Test-Path $withPics) -and
        ((Get-FileHash $withPics).Hash -ne (Get-FileHash $without).Hash)
    Check "pictures drawn $($size.s)@$($size.d)" $drawn ''
}
$picLog = @(Get-Content "$env:LOCALAPPDATA\DeskInfo\deskinfo.log" | Select-Object -Skip $logLines)
$missing = @($picLog -match 'Cannot load picture')
Check 'pictures: only the missing one is reported' ($missing.Count -ge 1 -and -not ($missing -match 'logo\.png|icon\.bmp')) ($missing -join '<br>')
$r = Run "--info-json --config `"$picCfg`""
$picInfo = $r.Text | ConvertFrom-Json
$computerRow = $picInfo.rows | Where-Object label -eq 'Computer:'
Check 'pictures: text outputs leave them out' (($picInfo.rows.Count -eq 2) -and ($computerRow.value -eq $env:COMPUTERNAME)) "$($picInfo.rows.Count) rows, '$($computerRow.value)'"

# ---- export
$csv = Join-Path $work 'inventory.csv'
$ecfg = Join-Path $work 'export.json'
Set-Content $ecfg ('{"export":{"enabled":true,"path":"' + ($csv -replace '\\', '\\') + '","format":"Csv","mode":"Append"}}')
Run "--export --config `"$ecfg`"" | Out-Null
Run "--export --config `"$ecfg`"" | Out-Null
$lines = if (Test-Path $csv) { @(Get-Content $csv) } else { @() }
Check 'CSV export append' ($lines.Count -eq 3 -and $lines[0] -like 'Timestamp,ComputerName,*') "$($lines.Count) lines"
if (Test-Path $csv) { Copy-Item $csv $Out }

# ---- real run on the runner's desktop. A BgInfo logon line first (a .bgi named on its own,
# /timer:0 /nolicprompt), then the default profile, which the screenshot below shows.
$r = Run "`"$PSScriptRoot\..\samples\00-default.bgi`" /timer:0 /nolicprompt"
Check 'BgInfo command line' ($r.Code -eq 0) "exit $($r.Code) $($r.Text)"
$r = Run '/timer:0'
$rendered = @(Get-ChildItem "$env:LOCALAPPDATA\DeskInfo\rendered\*.png" -ErrorAction SilentlyContinue)
Check 'apply to desktop' ($r.Code -eq 0 -and $rendered.Count -ge 1) "$($rendered.Count) monitor image(s)"
$r = Run '/taskbar'
Check 'unsupported BgInfo switch refused' ($r.Code -eq 2) "exit $($r.Code)"
$rendered | Copy-Item -Destination $Out -ErrorAction SilentlyContinue
try {
    Add-Type -AssemblyName System.Windows.Forms
    $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $shot = [System.Drawing.Bitmap]::new($b.Width, $b.Height)
    $sg = [System.Drawing.Graphics]::FromImage($shot)
    $sg.CopyFromScreen($b.Left, $b.Top, 0, 0, $shot.Size)
    $shot.Save((Join-Path $Out 'desktop-after-apply.png')); $sg.Dispose(); $shot.Dispose()
} catch { $summary.Add("| ℹ️ | desktop screenshot | $($_.Exception.Message) |") }

# ---- watch mode: stays up, costs little, stops on request. Drawing runs in child processes, so the
# resident process must not have the graphics/COM DLLs loaded.
$floorKB = $null
if ($Floor -and (Test-Path $Floor)) {
    $f = Start-Process -FilePath (Resolve-Path $Floor).Path -PassThru
    Start-Sleep -Seconds 5
    $f.Refresh()
    $floorKB = [math]::Round($f.PrivateMemorySize64 / 1KB)
    $summary.Add("| ℹ️ | baseline: empty windowed process | private $floorKB KB, working set $([math]::Round($f.WorkingSet64 / 1KB)) KB, threads $($f.Threads.Count), $(@($f.Modules).Count) modules |")
    $f.Kill()
}
$logFile = "$env:LOCALAPPDATA\DeskInfo\deskinfo.log"
$logBefore = if (Test-Path $logFile) { @(Get-Content $logFile).Count } else { 0 }
$env:DESKINFO_TRACE = '1'
$w = Start-Process -FilePath $Exe -ArgumentList '--watch' -PassThru
$env:DESKINFO_TRACE = $null
Start-Sleep -Seconds 10
$w.Refresh()
if (-not $w.HasExited) {
    $priv = [math]::Round($w.PrivateMemorySize64 / 1KB)
    $ws = [math]::Round($w.WorkingSet64 / 1KB)
    $mods = @($w.Modules | ForEach-Object { $_.ModuleName.ToLower() })
    # The settings window (DeskInfo.dll, .NET and WinUI) sits in the same folder, but must not load here.
    $heavy = @($mods | Where-Object { $_ -in 'd2d1.dll', 'dwrite.dll', 'windowscodecs.dll', 'ole32.dll', 'oleaut32.dll', 'shell32.dll', 'wbemprox.dll', 'fastprox.dll', 'deskinfo.dll', 'coremessagingxp.dll', 'dwritecore.dll', 'mrm.dll' -or $_ -like 'microsoft.*' })
    $cpu = [math]::Round($w.TotalProcessorTime.TotalSeconds, 2)
    Start-Sleep -Seconds 10
    $w.Refresh()
    $idleCpu = [math]::Round($w.TotalProcessorTime.TotalSeconds - $cpu, 3)
    $newLog = @(Get-Content $logFile | Select-Object -Skip $logBefore)
    Check 'watch: running' $true "threads $($w.Threads.Count), working set $ws KB, $($mods.Count) modules"
    if ($null -ne $floorKB) {
        # What DeskInfo adds on top of what Windows charges any windowed process.
        $over = $priv - $floorKB
        Check 'watch: overhead over the baseline under 384 KB' ($over -lt 384) "$priv KB private = baseline $floorKB KB + $over KB"
    } else {
        Check 'watch: private memory under 1.5 MB' ($priv -lt 1536) "$priv KB"
    }
    Check 'watch: no drawing/WMI/shell/settings-window DLLs loaded' ($heavy.Count -eq 0) ($heavy -join ', ')
    Check 'watch: first redraw ran in a child' (($newLog -match 'Redraw: manual').Count -ge 1 -and -not ($newLog -match 'Render failed')) (($newLog | Select-Object -Last 3) -join '<br>')
    Check 'watch: idle CPU over 10 s' ($idleCpu -lt 0.05) "$idleCpu s"
    $summary.Add("| ℹ️ | watch: modules | $($mods -join ', ') |")
    $summary.Add("| ℹ️ | watch: startup trace | $((@($newLog -match 'trace ') -replace '^\S+ \S+\s+', '') -join '<br>') |")
    Run '--stop' | Out-Null
    Check 'watch: --stop' ($w.WaitForExit(10000)) ''
} else {
    Check 'watch: running' $false "exited with $($w.ExitCode)"
}

$r = Run '--restore'
Check 'restore' ($r.Code -eq 0) ''

Copy-Item "$env:LOCALAPPDATA\DeskInfo\deskinfo.log" $Out -ErrorAction SilentlyContinue

# ---- report
$report = @('### DeskInfo engine smoke tests', '', '| | Test | Detail |', '|---|---|---|') + $summary
$report -join "`n" | Out-File -Append -Encoding utf8 ($env:GITHUB_STEP_SUMMARY ?? (Join-Path $Out 'summary.md'))
$report -join "`n" | Out-File -Encoding utf8 (Join-Path $Out 'summary.md')
$report | ForEach-Object { Write-Host $_ }
if ($failures.Count -gt 0) { throw "Failed: $($failures -join ', ')" }
