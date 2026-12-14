Add-Type -AssemblyName System.Drawing
Set-Location "C:\Work Related\WeWorkRem\Hack\own"
New-Item -ItemType Directory -Force assets | Out-Null

function Draw-Logo([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap $size, $size
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $g.Clear([System.Drawing.Color]::Transparent)
    $s = $size / 256.0

    # dark rounded tile
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $r = 56 * $s
    $d = 2 * $r
    $x0 = 8 * $s; $y0 = 8 * $s; $w = $size - 16 * $s; $h = $size - 16 * $s
    $path.AddArc($x0, $y0, $d, $d, 180, 90)
    $path.AddArc($x0 + $w - $d, $y0, $d, $d, 270, 90)
    $path.AddArc($x0 + $w - $d, $y0 + $h - $d, $d, $d, 0, 90)
    $path.AddArc($x0, $y0 + $h - $d, $d, $d, 90, 90)
    $path.CloseFigure()
    $tile = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        (New-Object System.Drawing.PointF 0, 0),
        (New-Object System.Drawing.PointF $size, $size),
        [System.Drawing.Color]::FromArgb(255, 22, 30, 36),
        [System.Drawing.Color]::FromArgb(255, 10, 14, 18))
    $g.FillPath($tile, $path)

    # accent ring with a gap at the top right (power symbol)
    $pen = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(255, 74, 222, 128)), (24 * $s)
    $pen.StartCap = 'Round'; $pen.EndCap = 'Round'
    $m = 128 * $s; $rr = 66 * $s
    $g.DrawArc($pen, $m - $rr, $m - $rr, 2 * $rr, 2 * $rr, -62, 304)

    # stem through the gap
    $pen2 = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(255, 74, 222, 128)), (24 * $s)
    $pen2.StartCap = 'Round'; $pen2.EndCap = 'Round'
    $g.DrawLine($pen2, $m, ($m - $rr - 26 * $s), $m, ($m - 14 * $s))

    # inner dot
    $dot = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 236, 253, 245))
    $di = 26 * $s
    $g.FillEllipse($dot, $m - $di / 2, $m - $di / 2 + 10 * $s, $di, $di)

    $g.Dispose()
    return $bmp
}

$master = Draw-Logo 256
$master.Save("$PWD\assets\own.png", [System.Drawing.Imaging.ImageFormat]::Png)
$master.Dispose()

# multi-size .ico (PNG entries, Vista+)
$sizes = 16, 24, 32, 48, 64, 128, 256
$blobs = @()
foreach ($sz in $sizes) {
    $b = Draw-Logo $sz
    $ms = New-Object System.IO.MemoryStream
    $b.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $blobs += , $ms.ToArray()
    $b.Dispose(); $ms.Dispose()
}
$fs = [IO.File]::Create("$PWD\assets\own.ico")
$bw = New-Object System.IO.BinaryWriter $fs
$bw.Write([UInt16]0); $bw.Write([UInt16]1); $bw.Write([UInt16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $sz = $sizes[$i]; $len = $blobs[$i].Length
    $bw.Write([Byte]$(if ($sz -ge 256) { 0 } else { $sz }))
    $bw.Write([Byte]$(if ($sz -ge 256) { 0 } else { $sz }))
    $bw.Write([Byte]0); $bw.Write([Byte]0)
    $bw.Write([UInt16]1); $bw.Write([UInt16]32)
    $bw.Write([UInt32]$len); $bw.Write([UInt32]$offset)
    $offset += $len
}
foreach ($blob in $blobs) { $bw.Write($blob) }
$bw.Flush(); $fs.Close()

"png: " + (Get-Item "$PWD\assets\own.png").Length
"ico: " + (Get-Item "$PWD\assets\own.ico").Length

