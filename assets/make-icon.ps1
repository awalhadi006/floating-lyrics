# Membuat assets/app.ico dari logo di design/Logo aplikasi-html (mark gelap).
# Jalankan ulang kalau desain logo berubah: powershell -File assets\make-icon.ps1
#
# Frame < 256 px ditulis sebagai DIB 32-bit (bukan PNG): shell Windows hanya
# menerima PNG untuk frame 256 px, ukuran kecil harus BMP.
Add-Type -AssemblyName System.Drawing

$Design  = 128.0
$ColBg   = [System.Drawing.ColorTranslator]::FromHtml("#181a21")
$ColLine = [System.Drawing.ColorTranslator]::FromHtml("#2a2d38")
$ColDim  = [System.Drawing.ColorTranslator]::FromHtml("#5b6171")
$ColMint = [System.Drawing.ColorTranslator]::FromHtml("#8cf0cf")
# mint 30% di atas bg (track baris aktif)
$ColTrack = [System.Drawing.Color]::FromArgb(255,
    [int](24 + (140 - 24) * 0.3),
    [int](26 + (240 - 26) * 0.3),
    [int](33 + (207 - 33) * 0.3))

function RoundedPath([float]$x, [float]$y, [float]$w, [float]$h, [float]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $r * 2
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    return $p
}

function Draw-Logo([int]$size) {
    $k = $size / $Design
    $bmp = New-Object System.Drawing.Bitmap $size, $size, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)

    $bgPath = RoundedPath 0 0 ($Design * $k) ($Design * $k) (30 * $k)
    $g.FillPath((New-Object System.Drawing.SolidBrush $ColBg), $bgPath)

    $border = RoundedPath (1 * $k) (1 * $k) (126 * $k) (126 * $k) (29 * $k)
    $pen = New-Object System.Drawing.Pen $ColLine, (2 * $k)
    $g.DrawPath($pen, $border)

    $mintBrush  = New-Object System.Drawing.SolidBrush $ColMint
    $dimBrush   = New-Object System.Drawing.SolidBrush $ColDim
    $trackBrush = New-Object System.Drawing.SolidBrush $ColTrack

    # baris 1: redup
    $g.FillPath($dimBrush, (RoundedPath (28 * $k) (30 * $k) (48 * $k) (12 * $k) (6 * $k)))
    # baris 2: track + isi mint
    $g.FillPath($trackBrush, (RoundedPath (28 * $k) (54 * $k) (72 * $k) (20 * $k) (10 * $k)))
    $g.FillPath($mintBrush, (RoundedPath (28 * $k) (54 * $k) (44 * $k) (20 * $k) (10 * $k)))
    # baris 3: redup
    $g.FillPath($dimBrush, (RoundedPath (28 * $k) (86 * $k) (56 * $k) (12 * $k) (6 * $k)))

    $pen.Dispose(); $mintBrush.Dispose(); $dimBrush.Dispose(); $trackBrush.Dispose()
    $g.Dispose()
    return $bmp
}

function Get-PixelRows([System.Drawing.Bitmap]$bmp) {
    $rect = New-Object System.Drawing.Rectangle 0, 0, $bmp.Width, $bmp.Height
    $data = $bmp.LockBits($rect, [System.Drawing.Imaging.ImageLockMode]::ReadOnly, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $raw = New-Object byte[] ($data.Stride * $bmp.Height)
    [System.Runtime.InteropServices.Marshal]::Copy($data.Scan0, $raw, 0, $raw.Length)
    $bmp.UnlockBits($data)
    return ,@($raw, $data.Stride)
}

function New-PngFrame([int]$size) {
    $bmp = Draw-Logo $size
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    $bytes = $ms.ToArray()
    $ms.Dispose()
    return ,$bytes
}

function New-DibFrame([int]$size) {
    $bmp = Draw-Logo $size
    $rows = Get-PixelRows $bmp
    $raw = $rows[0]
    $stride = $rows[1]
    $bmp.Dispose()

    $maskRow = [int]([Math]::Floor(($size + 31) / 32)) * 4
    $ms = New-Object System.IO.MemoryStream
    $bw = New-Object System.IO.BinaryWriter $ms

    # BITMAPINFOHEADER: height x2 karena XOR + AND mask.
    $bw.Write([UInt32]40)
    $bw.Write([Int32]$size)
    $bw.Write([Int32]($size * 2))
    $bw.Write([UInt16]1)
    $bw.Write([UInt16]32)
    $bw.Write([UInt32]0)
    $bw.Write([UInt32]($size * $size * 4))
    $bw.Write([Int32]0)
    $bw.Write([Int32]0)
    $bw.Write([UInt32]0)
    $bw.Write([UInt32]0)

    # XOR: BGRA, baris dibalik (DIB bottom-up).
    for ($y = $size - 1; $y -ge 0; $y--) {
        $bw.Write($raw, $y * $stride, $size * 4)
    }
    # AND mask: 1 = transparan.
    $mask = New-Object byte[] ($maskRow * $size)
    for ($y = 0; $y -lt $size; $y++) {
        $src = ($size - 1 - $y) * $stride
        for ($x = 0; $x -lt $size; $x++) {
            if ($raw[$src + $x * 4 + 3] -eq 0) {
                $mask[$y * $maskRow + [Math]::Floor($x / 8)] = $mask[$y * $maskRow + [Math]::Floor($x / 8)] -bor (0x80 -shr ($x % 8))
            }
        }
    }
    $bw.Write($mask)
    $bw.Flush()
    $bytes = $ms.ToArray()
    $bw.Dispose(); $ms.Dispose()
    return ,$bytes
}

$sizes = @(256, 128, 64, 48, 32, 24, 16)
$images = @{}
foreach ($sz in $sizes) {
    if ($sz -eq 256) { $images[$sz] = New-PngFrame $sz } else { $images[$sz] = New-DibFrame $sz }
}

$out = "D:\floating-lyrics\assets\app.ico"
$fs = [System.IO.File]::Create($out)
$w = New-Object System.IO.BinaryWriter $fs
$w.Write([UInt16]0)                 # reserved
$w.Write([UInt16]1)                 # type: icon
$w.Write([UInt16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
foreach ($sz in $sizes) {
    $data = $images[$sz]
    $dim = if ($sz -eq 256) { 0 } else { $sz }
    $w.Write([byte]$dim)
    $w.Write([byte]$dim)
    $w.Write([byte]0)               # palette
    $w.Write([byte]0)               # reserved
    $w.Write([UInt16]1)             # planes
    $w.Write([UInt16]32)            # bit depth
    $w.Write([UInt32]$data.Length)
    $w.Write([UInt32]$offset)
    $offset += $data.Length
}
foreach ($sz in $sizes) { $w.Write($images[$sz]) }
$w.Close()
$fs.Close()

$ico = New-Object System.Drawing.Icon $out
Write-Output ("app.ico dibuat: {0} bytes, ikon default {1}x{2}" -f (Get-Item $out).Length, $ico.Width, $ico.Height)
$ico.Dispose()
# RGBA mentah 64x64 untuk ikon window eframe (IconData; alpha tidak dipremultiply).
$size = 64
$bmp = Draw-Logo $size
$rect = New-Object System.Drawing.Rectangle 0, 0, $size, $size
$data = $bmp.LockBits($rect, [System.Drawing.Imaging.ImageLockMode]::ReadOnly, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$raw = New-Object byte[] ($data.Stride * $size)
[System.Runtime.InteropServices.Marshal]::Copy($data.Scan0, $raw, 0, $raw.Length)
$bmp.UnlockBits($data)
$rgba = New-Object byte[] ($size * $size * 4)
for ($y = 0; $y -lt $size; $y++) {
    for ($x = 0; $x -lt $size; $x++) {
        $i = $y * $data.Stride + $x * 4
        $o = ($y * $size + $x) * 4
        $rgba[$o] = $raw[$i + 2]       # R (sumber BGRA)
        $rgba[$o + 1] = $raw[$i + 1]   # G
        $rgba[$o + 2] = $raw[$i]       # B
        $rgba[$o + 3] = $raw[$i + 3]   # A
    }
}
[System.IO.File]::WriteAllBytes("D:\floating-lyrics\assets\icon.rgba", $rgba)
$bmp.Dispose()
Write-Output ("icon.rgba dibuat: {0} bytes" -f $rgba.Length)
