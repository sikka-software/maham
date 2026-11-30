# Regenerates the Maham app icon set from the brand symbol:
# a violet rounded square with the white Maham "M" mark.
#
# Source: assets/brand/maham-symbol.svg
# Usage:  powershell -ExecutionPolicy Bypass -File scripts/make-icon.ps1

$ErrorActionPreference = "Stop"

Add-Type -AssemblyName System.Drawing

$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot ".."))
$symbolPath = Join-Path $root "assets\brand\maham-symbol.svg"
$faviconPath = Join-Path $root "apps\web\favicon.svg"
$outDir = Join-Path $root "apps\desktop\assets\icons"

if (-not (Test-Path $symbolPath)) {
    throw "Brand symbol not found: $symbolPath"
}

New-Item -ItemType Directory -Force -Path $outDir | Out-Null

$canvas = 1024
$margin = 84
$radius = 232
$topColor = [Drawing.Color]::FromArgb(255, 139, 92, 246)     # #8B5CF6
$bottomColor = [Drawing.Color]::FromArgb(255, 109, 74, 230)  # #6D4AE6

function Get-SvgSymbol {
    param([string]$Path)

    $svg = Get-Content -Path $Path -Raw
    $viewBox = [regex]::Match($svg, 'viewBox="([^"]+)"')
    if (-not $viewBox.Success) {
        throw "Missing viewBox in $Path"
    }

    $box = $viewBox.Groups[1].Value -split '[\s,]+' |
        ForEach-Object { [double]::Parse($_, [Globalization.CultureInfo]::InvariantCulture) }
    if ($box.Count -ne 4) {
        throw "Unexpected viewBox in $Path"
    }

    $pathMatch = [regex]::Match($svg, '<path\s+[^>]*\bd="([^"]+)"')
    if (-not $pathMatch.Success) {
        throw "Missing <path d=...> in $Path"
    }

    return [pscustomobject]@{
        Data   = $pathMatch.Groups[1].Value
        Width  = $box[2]
        Height = $box[3]
    }
}

function Test-SvgNumber {
    param([string]$Token)
    return $Token -match '^-?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?$'
}

function Get-SvgNumber {
    param([Collections.Generic.Queue[string]]$Tokens)

    if ($Tokens.Count -eq 0) {
        throw "Unexpected end of SVG path data"
    }
    return [double]::Parse(
        $Tokens.Dequeue(),
        [Globalization.CultureInfo]::InvariantCulture
    )
}

# Minimal SVG path reader for the commands used by the brand mark. Coordinates
# stay in viewBox space; callers scale the finished GraphicsPath.
function New-SvgGraphicsPath {
    param([string]$Data)

    $tokens = [Collections.Generic.Queue[string]]::new()
    foreach ($match in [regex]::Matches(
        $Data,
        '[MmLlHhVvCcSsZz]|-?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?'
    )) {
        $tokens.Enqueue($match.Value)
    }

    $path = [Drawing.Drawing2D.GraphicsPath]::new()
    $command = $null
    $cx = 0.0
    $cy = 0.0
    $sx = 0.0
    $sy = 0.0
    $lastCubic = $null
    $open = $false

    while ($tokens.Count -gt 0) {
        if (-not (Test-SvgNumber $tokens.Peek())) {
            $command = $tokens.Dequeue()

            if ($command -match '^[Zz]$') {
                if ($open) {
                    $path.CloseFigure()
                    $open = $false
                }
                $cx = $sx
                $cy = $sy
                $lastCubic = $null
                $command = $null
                continue
            }

            if ($command -match '^[Mm]$') {
                $x = Get-SvgNumber $tokens
                $y = Get-SvgNumber $tokens
                if ([char]::IsLower($command[0])) {
                    $x += $cx
                    $y += $cy
                }
                if ($open) {
                    $path.CloseFigure()
                }
                $path.StartFigure()
                $open = $true
                $cx = $x
                $cy = $y
                $sx = $x
                $sy = $y
                $lastCubic = $null
                $command = if ([char]::IsLower($command[0])) { 'l' } else { 'L' }
                continue
            }

            if ($command -notmatch '^[LlHhVvCcSs]$') {
                throw "Unsupported SVG path command: $command"
            }
        }

        if ($null -eq $command) {
            throw "SVG path data is missing a command"
        }

        $relative = [char]::IsLower($command[0])
        $upper = $command.ToUpperInvariant()

        switch ($upper) {
            'L' {
                $x = Get-SvgNumber $tokens
                $y = Get-SvgNumber $tokens
                if ($relative) {
                    $x += $cx
                    $y += $cy
                }
                $path.AddLine([single]$cx, [single]$cy, [single]$x, [single]$y)
                $cx = $x
                $cy = $y
                $lastCubic = $null
            }
            'H' {
                $x = Get-SvgNumber $tokens
                if ($relative) {
                    $x += $cx
                }
                $path.AddLine([single]$cx, [single]$cy, [single]$x, [single]$cy)
                $cx = $x
                $lastCubic = $null
            }
            'V' {
                $y = Get-SvgNumber $tokens
                if ($relative) {
                    $y += $cy
                }
                $path.AddLine([single]$cx, [single]$cy, [single]$cx, [single]$y)
                $cy = $y
                $lastCubic = $null
            }
            'C' {
                $x1 = Get-SvgNumber $tokens
                $y1 = Get-SvgNumber $tokens
                $x2 = Get-SvgNumber $tokens
                $y2 = Get-SvgNumber $tokens
                $x = Get-SvgNumber $tokens
                $y = Get-SvgNumber $tokens
                if ($relative) {
                    $x1 += $cx
                    $y1 += $cy
                    $x2 += $cx
                    $y2 += $cy
                    $x += $cx
                    $y += $cy
                }
                $path.AddBezier(
                    [single]$cx, [single]$cy,
                    [single]$x1, [single]$y1,
                    [single]$x2, [single]$y2,
                    [single]$x, [single]$y
                )
                $lastCubic = [Drawing.PointF]::new([single]$x2, [single]$y2)
                $cx = $x
                $cy = $y
            }
            'S' {
                $x2 = Get-SvgNumber $tokens
                $y2 = Get-SvgNumber $tokens
                $x = Get-SvgNumber $tokens
                $y = Get-SvgNumber $tokens
                if ($relative) {
                    $x2 += $cx
                    $y2 += $cy
                    $x += $cx
                    $y += $cy
                }
                if ($null -ne $lastCubic) {
                    $x1 = 2 * $cx - $lastCubic.X
                    $y1 = 2 * $cy - $lastCubic.Y
                } else {
                    $x1 = $cx
                    $y1 = $cy
                }
                $path.AddBezier(
                    [single]$cx, [single]$cy,
                    [single]$x1, [single]$y1,
                    [single]$x2, [single]$y2,
                    [single]$x, [single]$y
                )
                $lastCubic = [Drawing.PointF]::new([single]$x2, [single]$y2)
                $cx = $x
                $cy = $y
            }
        }
    }

    if ($open) {
        $path.CloseFigure()
    }
    return $path
}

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
    param([int]$Size, [pscustomobject]$Symbol)

    $bitmap = [Drawing.Bitmap]::new($Size, $Size, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    $graphics.SmoothingMode = [Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $graphics.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $graphics.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $graphics.CompositingQuality = [Drawing.Drawing2D.CompositingQuality]::HighQuality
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

    # Scale the SVG symbol to 58% of the tile and center it.
    $symbolWidth = $rect.Width * 0.58
    $symbolScale = $symbolWidth / $Symbol.Width
    $symbolHeight = $Symbol.Height * $symbolScale
    $symbolX = $rect.X + ($rect.Width - $symbolWidth) / 2.0
    $symbolY = $rect.Y + ($rect.Height - $symbolHeight) / 2.0

    $symbolPath = New-SvgGraphicsPath -Data $Symbol.Data
    $matrix = [Drawing.Drawing2D.Matrix]::new()
    $matrix.Translate([single]$symbolX, [single]$symbolY)
    $matrix.Scale([single]$symbolScale, [single]$symbolScale)
    $symbolPath.Transform($matrix)

    $white = [Drawing.SolidBrush]::new([Drawing.Color]::White)
    $graphics.FillPath($white, $symbolPath)

    $matrix.Dispose()
    $symbolPath.Dispose()
    $white.Dispose()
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
    param([string]$Path, [pscustomobject]$Symbol)

    $sizes = @(16, 24, 32, 48, 64, 128, 256)
    $images = @()

    foreach ($size in $sizes) {
        $bitmap = New-Tile -Size $size -Symbol $Symbol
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
    param([string]$Path, [pscustomobject]$Symbol)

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
            $bitmap = New-Tile -Size $size -Symbol $Symbol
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

function Save-Favicon {
    param([string]$Path, [pscustomobject]$Symbol)

    $size = 96.0
    $symbolWidth = $size * 0.58
    $scale = $symbolWidth / $Symbol.Width
    $symbolHeight = $Symbol.Height * $scale
    $x = ($size - $symbolWidth) / 2.0
    $y = ($size - $symbolHeight) / 2.0
    $transform = [string]::Format(
        [Globalization.CultureInfo]::InvariantCulture,
        "translate({0:0.###} {1:0.###}) scale({2:0.#####})",
        $x,
        $y,
        $scale
    )

    $svg = @"
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96">
  <defs>
    <linearGradient id="tile" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#8B5CF6"/>
      <stop offset="1" stop-color="#6D4AE6"/>
    </linearGradient>
  </defs>
  <rect width="96" height="96" rx="22" fill="url(#tile)"/>
  <path d="$($Symbol.Data)" transform="$transform" fill="#FFFFFF"/>
</svg>
"@

    $svg = $svg -replace "`r`n", "`n"
    if (-not $svg.EndsWith("`n")) {
        $svg += "`n"
    }
    [IO.File]::WriteAllText($Path, $svg, [Text.UTF8Encoding]::new($false))
}

$symbol = Get-SvgSymbol -Path $symbolPath

Write-Host "Rendering 1024px master..."
$master = New-Tile -Size $canvas -Symbol $symbol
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
Save-Ico -Path (Join-Path $outDir "icon.ico") -Symbol $symbol

Write-Host "Writing icon.icns..."
Save-Icns -Path (Join-Path $outDir "icon.icns") -Symbol $symbol

Write-Host "Writing web favicon..."
Save-Favicon -Path $faviconPath -Symbol $symbol

Write-Host "Done. Icons written to $outDir"
Get-ChildItem $outDir | Select-Object Name, Length
