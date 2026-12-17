# Builds settings/Assets/AppIcon.ico from the three drawings in this folder:
#   icon-16.svg   for 16 and 20 px  (drawn on a 16-pixel grid)
#   icon-32.svg   for 24, 32, 40 px (drawn on a 32-pixel grid)
#   icon-256.svg  for 48, 64, 256 px
# Microsoft Edge (installed with Windows) draws the SVGs, headless, onto one transparent sheet;
# each size is cut out of it and stored as a PNG inside the .ico, which Windows has read since
# Vista. DeskInfo.exe gets the same file as its icon resource (engine/build.rs), and the windows
# use it for their title bar and taskbar button.
# Usage: pwsh art/make-icon.ps1 [-Preview preview.png]
param([string] $Preview)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$art = $PSScriptRoot
$ico = Join-Path $art '..\settings\Assets\AppIcon.ico'
$sizes = @(16, 20, 24, 32, 40, 48, 64, 256)
function Drawing([int] $size) { if ($size -le 20) { 'icon-16.svg' } elseif ($size -le 40) { 'icon-32.svg' } else { 'icon-256.svg' } }
$edge = @("${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe", "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe") |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $edge) { throw 'Microsoft Edge is needed to draw the SVGs.' }

$work = Join-Path ([IO.Path]::GetTempPath()) "deskinfo-icon-$PID"
New-Item -ItemType Directory -Force $work | Out-Null
try {
    # One row of images, each in its own 300 px column, at exactly its size.
    $images = foreach ($i in 0..($sizes.Count - 1)) {
        $size = $sizes[$i]; $svg = (Join-Path $art (Drawing $size)).Replace('\', '/')
        "<img src='file:///$svg' style='position:absolute;left:$($i * 300)px;top:0;width:${size}px;height:${size}px'>"
    }
    $html = Join-Path $work 'sheet.html'
    "<!DOCTYPE html><html><body style='margin:0;background:transparent'>$($images -join '')</body></html>" | Set-Content $html -Encoding utf8
    $sheet = Join-Path $work 'sheet.png'
    $width = $sizes.Count * 300
    & $edge --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=1 --default-background-color=00000000 `
        "--user-data-dir=$work\profile" "--window-size=$width,300" "--screenshot=$sheet" "file:///$($html.Replace('\', '/'))" 2>$null | Out-Null
    $deadline = (Get-Date).AddSeconds(30)
    while (-not (Test-Path $sheet) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 200 }
    if (-not (Test-Path $sheet)) { throw 'Edge did not draw the icon sheet.' }
    Start-Sleep -Milliseconds 300

    $bitmap = [Drawing.Bitmap]::new($sheet)
    if ($bitmap.GetPixel(299, 299).A -ne 0) { throw 'The sheet is not transparent: Edge ignored --default-background-color.' }
    $pngs = [Collections.Generic.List[byte[]]]::new()
    $i = 0
    foreach ($size in $sizes) {
        $crop = $bitmap.Clone([Drawing.Rectangle]::new($i * 300, 0, $size, $size), [Drawing.Imaging.PixelFormat]::Format32bppArgb)
        $stream = [IO.MemoryStream]::new(); $crop.Save($stream, [Drawing.Imaging.ImageFormat]::Png); $crop.Dispose()
        $pngs.Add($stream.ToArray()); $i++
    }
    $bitmap.Dispose()

    # The .ico: a 6-byte header, a 16-byte entry per image, then the images.
    $out = [IO.MemoryStream]::new(); $w = [IO.BinaryWriter]::new($out)
    $w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$pngs.Count)
    $offset = 6 + 16 * $pngs.Count
    foreach ($i in 0..($sizes.Count - 1)) {
        $size = $sizes[$i]; $data = $pngs[$i]
        $w.Write([byte]($size % 256)); $w.Write([byte]($size % 256)) # 0 means 256
        $w.Write([byte]0); $w.Write([byte]0); $w.Write([uint16]1); $w.Write([uint16]32)
        $w.Write([uint32]$data.Length); $w.Write([uint32]$offset); $offset += $data.Length
    }
    foreach ($data in $pngs) { $w.Write($data) }
    $w.Flush(); [IO.File]::WriteAllBytes((Resolve-Path (Split-Path $ico)).Path + '\AppIcon.ico', $out.ToArray())
    "Wrote $ico ($($out.Length) bytes): $($sizes -join ', ') px"

    if ($Preview) {
        # Every size on a light and a dark background, as in Windows' light and dark themes.
        $sheetImage = [Drawing.Bitmap]::new($sheet)
        $row = 300; $img = [Drawing.Bitmap]::new([int](40 + ($sizes | Measure-Object -Sum).Sum + 20 * $sizes.Count), 2 * $row)
        $g = [Drawing.Graphics]::FromImage($img)
        $g.FillRectangle([Drawing.SolidBrush]::new([Drawing.Color]::FromArgb(243, 243, 243)), 0, 0, $img.Width, $row)
        $g.FillRectangle([Drawing.SolidBrush]::new([Drawing.Color]::FromArgb(32, 32, 32)), 0, $row, $img.Width, $row)
        foreach ($band in 0, 1) {
            $x = 20; $i = 0
            foreach ($size in $sizes) {
                $g.DrawImage($sheetImage, [Drawing.Rectangle]::new($x, [int]($band * $row + ($row - $size) / 2), $size, $size), [Drawing.Rectangle]::new($i * 300, 0, $size, $size), [Drawing.GraphicsUnit]::Pixel)
                $x += $size + 20; $i++
            }
        }
        $g.Dispose(); $img.Save($Preview, [Drawing.Imaging.ImageFormat]::Png); $img.Dispose(); $sheetImage.Dispose()
        "Wrote $Preview"
    }
}
finally {
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}
