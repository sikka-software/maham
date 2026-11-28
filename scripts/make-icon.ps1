# Regenerates the Maham app icon set from the in-app brand mark:
# a violet rounded square with a white "M" in IBM Plex Sans SemiBold.
#
# Usage: powershell -ExecutionPolicy Bypass -File scripts/make-icon.ps1

$ErrorActionPreference = "Stop"

Add-Type -AssemblyName System.Drawing

$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot ".."))
$fontPath = Join-Path $root "crates\ui-egui\assets\fonts\IBMPlexSans-SemiBold.ttf"
$outDir = Join-Path $root "apps\desktop\assets\icons"

if (-not (Test-Path $fontPath)) {
    throw "Brand font not found: $fontPath"
}

New-Item -ItemType Directory -Force -Path $outDir | Out-Null

$canvas = 1024
$margin = 84
$radius = 232
$topColor = [Drawing.Color]::FromArgb(255, 139, 92, 246)     # #8B5CF6
$bottomColor = [Drawing.Color]::FromArgb(255, 109, 74, 230)  # #6D4AE6

function New-RoundedPath {
    param([Drawing.RectangleF]$Rect, [float]$Radius)

    $path = [Drawing.Drawing2D.GraphicsPath]::new()
    $diameter = $Radius * 2
    $path.AddArc($Rect.X, $Rect.Y, $diameter, $diameter, 180, 90)
    $path.AddArc($Rect.Right - $diameter, $Rect.Y, $diameter, $diameter, 270, 90)
    $path.AddArc($Rect.Right - $diameter, $Rect.Bottom - $diameter, $diameter, $diameter, 0, 90)
    $path.AddArc($Rect.X, $Rect.Bottom - $diameter, $diameter, $diameter, 90, 90)
    $path.CloseFigure()
    return $path
}

function New-Tile {
    param([int]$Size)

    $bitmap = [Drawing.Bitmap]::new($Size, $Size, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    $graphics.SmoothingMode = [Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $graphics.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $graphics.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $graphics.CompositingQuality = [Drawing.Drawing2D.CompositingQuality]::HighQuality
    $graphics.TextRenderingHint = [Drawing.Text.TextRenderingHint]::AntiAlias
    $graphics.Clear([Drawing.Color]::Transparent)

    $scale = $Size / 1024.0
    $inset = $margin * $scale
    $rect = [Drawing.RectangleF]::new($inset, $inset, $Size - ($inset * 2), $Size - ($inset * 2))
    $path = New-RoundedPath -Rect $rect -Radius ($radius * $scale)

    $gradient = [Drawing.Drawing2D.LinearGradientBrush]::new(
        $rect,
        $topColor,
        $bottomColor,
        45.0
    )
    $graphics.FillPath($gradient, $path)

    # Soft top highlight for a little depth.
    $highlightRect = [Drawing.RectangleF]::new($rect.X, $rect.Y, $rect.Width, $rect.Height * 0.55)
    $highlight = [Drawing.Drawing2D.LinearGradientBrush]::new(
        $highlightRect,
        [Drawing.Color]::FromArgb(38, 255, 255, 255),
        [Drawing.Color]::FromArgb(0, 255, 255, 255),
        [Drawing.Drawing2D.LinearGradientMode]::Vertical
    )
    $oldClip = $graphics.Clip
    $graphics.SetClip($path)
    $graphics.FillRectangle($highlight, $highlightRect)
    $graphics.Clip = $oldClip

    $fonts = [Drawing.Text.PrivateFontCollection]::new()
    $fonts.AddFontFile($fontPath)
    $family = $fonts.Families[0]
    $fontSize = [float]($Size * 0.60)
    $font = [Drawing.Font]::new(
        $family,
        $fontSize,
        [Drawing.FontStyle]::Regular,
        [Drawing.GraphicsUnit]::Pixel
    )
    $format = [Drawing.StringFormat]::GenericTypographic.Clone()
    $format.Alignment = [Drawing.StringAlignment]::Center
    $format.LineAlignment = [Drawing.StringAlignment]::Center
    $format.FormatFlags = $format.FormatFlags -bor [Drawing.StringFormatFlags]::NoClip

    $textRect = [Drawing.RectangleF]::new(
        0,
        [float]($Size * 0.015),
        $Size,
        $Size
    )
    $white = [Drawing.SolidBrush]::new([Drawing.Color]::White)
    $graphics.DrawString("M", $font, $white, $textRect, $format)

    $white.Dispose()
    $format.Dispose()
    $font.Dispose()
    $fonts.Dispose()
    $highlight.Dispose()
    $gradient.Dispose()
    $path.Dispose()
    $graphics.Dispose()

    return $bitmap
}

function Save-Png {
    param([Drawing.Bitmap]$Bitmap, [string]$Path)
    $Bitmap.Save($Path, [Drawing.Imaging.ImageFormat]::Png)
}

function Get-PngBytes {
    param([Drawing.Bitmap]$Bitmap)
    $stream = [IO.MemoryStream]::new()
    $Bitmap.Save($stream, [Drawing.Imaging.ImageFormat]::Png)
    $bytes = $stream.ToArray()
    $stream.Dispose()
    return ,$bytes
}

function Get-DibBytes {
    param([Drawing.Bitmap]$Bitmap)

    $size = $Bitmap.Width
    $rect = [Drawing.Rectangle]::new(0, 0, $size, $size)
    $data = $Bitmap.LockBits(
        $rect,
        [Drawing.Imaging.ImageLockMode]::ReadOnly,
        [Drawing.Imaging.PixelFormat]::Format32bppArgb
    )
    $stride = $data.Stride
    $pixels = [byte[]]::new($stride * $size)
    [Runtime.InteropServices.Marshal]::Copy($data.Scan0, $pixels, 0, $pixels.Length)
    $Bitmap.UnlockBits($data)

    $stream = [IO.MemoryStream]::new()
    $writer = [IO.BinaryWriter]::new($stream)

    # BITMAPINFOHEADER
    $writer.Write([uint32]40)
    $writer.Write([int32]$size)
    $writer.Write([int32]($size * 2))
    $writer.Write([uint16]1)
    $writer.Write([uint16]32)
    $writer.Write([uint32]0)
    $writer.Write([uint32]($size * $size * 4))
    $writer.Write([int32]0)
    $writer.Write([int32]0)
    $writer.Write([uint32]0)
    $writer.Write([uint32]0)

    for ($y = $size - 1; $y -ge 0; $y--) {
        $writer.Write($pixels, $y * $stride, $size * 4)
    }

    # 1-bit AND mask, padded to 4-byte rows.
    $maskRow = [int]([Math]::Ceiling($size / 32.0) * 4)
    $mask = [byte[]]::new($maskRow * $size)
    $writer.Write($mask, 0, $mask.Length)
    $writer.Flush()

    $bytes = $stream.ToArray()
    $writer.Dispose()
    $stream.Dispose()
    return ,$bytes
}

function Save-Ico {
    param([string]$Path)

    $sizes = @(16, 24, 32, 48, 64, 128, 256)
    $images = @()

    foreach ($size in $sizes) {
        $bitmap = New-Tile -Size $size
        $bytes = if ($size -ge 256) { Get-PngBytes -Bitmap $bitmap } else { Get-DibBytes -Bitmap $bitmap }
        $bitmap.Dispose()
        $images += [pscustomobject]@{ Size = $size; Bytes = $bytes }
    }

    $stream = [IO.File]::Create($Path)
    $writer = [IO.BinaryWriter]::new($stream)

    $writer.Write([uint16]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]$images.Count)

    $offset = 6 + (16 * $images.Count)
    foreach ($image in $images) {
        $dimension = if ($image.Size -ge 256) { 0 } else { $image.Size }
        $writer.Write([byte]$dimension)
        $writer.Write([byte]$dimension)
        $writer.Write([byte]0)
        $writer.Write([byte]0)
        $writer.Write([uint16]1)
        $writer.Write([uint16]32)
        $writer.Write([uint32]$image.Bytes.Length)
        $writer.Write([uint32]$offset)
        $offset += $image.Bytes.Length
    }

    foreach ($image in $images) {
        $writer.Write($image.Bytes)
    }

    $writer.Flush()
    $writer.Dispose()
    $stream.Dispose()
}

function Write-BigEndian32 {
    param([IO.BinaryWriter]$Writer, [uint32]$Value)
    $Writer.Write([byte](($Value -shr 24) -band 0xFF))
    $Writer.Write([byte](($Value -shr 16) -band 0xFF))
    $Writer.Write([byte](($Value -shr 8) -band 0xFF))
    $Writer.Write([byte]($Value -band 0xFF))
}

function Save-Icns {
    param([string]$Path)

    $entries = @(
        @{ Type = "icp4"; Size = 16 },
        @{ Type = "icp5"; Size = 32 },
        @{ Type = "icp6"; Size = 64 },
        @{ Type = "ic07"; Size = 128 },
        @{ Type = "ic08"; Size = 256 },
        @{ Type = "ic09"; Size = 512 },
        @{ Type = "ic10"; Size = 1024 },
        @{ Type = "ic11"; Size = 32 },
        @{ Type = "ic12"; Size = 64 },
        @{ Type = "ic13"; Size = 256 },
        @{ Type = "ic14"; Size = 512 }
    )

    $cache = @{}
    $blocks = @()

    foreach ($entry in $entries) {
        $size = $entry.Size
        if (-not $cache.ContainsKey($size)) {
            $bitmap = New-Tile -Size $size
            $cache[$size] = Get-PngBytes -Bitmap $bitmap
            $bitmap.Dispose()
        }
        $payload = $cache[$size]
        $block = [IO.MemoryStream]::new()
        $bw = [IO.BinaryWriter]::new($block)
        $bw.Write([Text.Encoding]::ASCII.GetBytes($entry.Type))
        Write-BigEndian32 -Writer $bw -Value ([uint32]($payload.Length + 8))
        $bw.Write($payload)
        $bw.Flush()
        $blocks += ,$block.ToArray()
        $bw.Dispose()
        $block.Dispose()
    }

    $total = 8
    foreach ($block in $blocks) { $total += $block.Length }

    $stream = [IO.File]::Create($Path)
    $writer = [IO.BinaryWriter]::new($stream)
    $writer.Write([Text.Encoding]::ASCII.GetBytes("icns"))
    Write-BigEndian32 -Writer $writer -Value ([uint32]$total)
    foreach ($block in $blocks) { $writer.Write($block) }
    $writer.Flush()
    $writer.Dispose()
    $stream.Dispose()
}

Write-Host "Rendering 1024px master..."
$master = New-Tile -Size $canvas
Save-Png -Bitmap $master -Path (Join-Path $outDir "icon.png")

foreach ($size in @(1024, 512, 256, 128, 64, 48, 32, 24, 16)) {
    $bitmap = if ($size -eq $canvas) { $master } else {
        $scaled = [Drawing.Bitmap]::new($size, $size, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
        $graphics = [Drawing.Graphics]::FromImage($scaled)
        $graphics.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $graphics.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
        $graphics.CompositingQuality = [Drawing.Drawing2D.CompositingQuality]::HighQuality
        $graphics.Clear([Drawing.Color]::Transparent)
        $graphics.DrawImage(
            $master,
            [Drawing.Rectangle]::new(0, 0, $size, $size),
            0,
            0,
            $master.Width,
            $master.Height,
            [Drawing.GraphicsUnit]::Pixel
        )
        $graphics.Dispose()
        $scaled
    }
    Save-Png -Bitmap $bitmap -Path (Join-Path $outDir "$($size)x$($size).png")
    if ($size -ne $canvas) { $bitmap.Dispose() }
}
$master.Dispose()

Write-Host "Writing icon.ico..."
Save-Ico -Path (Join-Path $outDir "icon.ico")

Write-Host "Writing icon.icns..."
Save-Icns -Path (Join-Path $outDir "icon.icns")

Write-Host "Done. Icons written to $outDir"
Get-ChildItem $outDir | Select-Object Name, Length
