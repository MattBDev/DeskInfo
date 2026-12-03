# Starts the settings app (and the --info window) from the packaged folder, checks it stays up,
# records memory, and takes screenshots. Usage: pwsh ci/settings-smoke.ps1 -Dir pkg\DeskInfo -Out dir
param([Parameter(Mandatory)] [string] $Dir, [Parameter(Mandatory)] [string] $Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$exe = (Resolve-Path (Join-Path $Dir 'Settings\DeskInfoSettings.exe')).Path
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$failed = @()
$rows = @('### Settings app smoke test', '', '| | Window | Detail |', '|---|---|---|')

function Shot([string] $name) {
    $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $bmp = [System.Drawing.Bitmap]::new($b.Width, $b.Height)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($b.Left, $b.Top, 0, 0, $bmp.Size)
    $bmp.Save((Join-Path $Out $name)); $g.Dispose(); $bmp.Dispose()
}

foreach ($case in @(@{ name = 'settings'; args = @() }, @{ name = 'info'; args = @('--info') })) {
    $p = if ($case.args.Count) { Start-Process $exe -ArgumentList $case.args -PassThru } else { Start-Process $exe -PassThru }
    Start-Sleep -Seconds 15
    $p.Refresh()
    if ($p.HasExited) {
        $rows += "| ❌ | $($case.name) | exited with $($p.ExitCode) |"; $failed += $case.name
        $err = Join-Path $env:LOCALAPPDATA 'DeskInfo\settings-error.txt'
        if (Test-Path $err) { $rows += "| | | $(Get-Content $err -Raw) |" }
        continue
    }
    $title = $p.MainWindowTitle
    $priv = [math]::Round($p.PrivateMemorySize64 / 1MB, 1)
    $ws = [math]::Round($p.WorkingSet64 / 1MB, 1)
    Shot "$($case.name).png"
    $rows += "| ✅ | $($case.name) | title '$title', private $priv MB, working set $ws MB |"
    if (-not $title) { $failed += "$($case.name) has no window" }
    $p.Kill(); $p.WaitForExit(5000) | Out-Null
}
$rows -join "`n" | Out-File -Append -Encoding utf8 $env:GITHUB_STEP_SUMMARY
$rows -join "`n" | Out-File -Encoding utf8 (Join-Path $Out 'summary.md')
$rows | ForEach-Object { Write-Host $_ }
if ($failed) { throw "Failed: $($failed -join ', ')" }
