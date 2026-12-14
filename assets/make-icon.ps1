# Draws the Vitals logo (a pulse line on a dark rounded square) into vitals.ico and vitals.png.
Add-Type -AssemblyName System.Drawing
$sizes = 16, 24, 32, 48, 64, 256
$images = foreach ($size in $sizes) {
    $bitmap = New-Object Drawing.Bitmap $size, $size
    $g = [Drawing.Graphics]::FromImage($bitmap)
    $g.SmoothingMode = 'AntiAlias'
    $r = $size * 0.44; $edge = $size - 1
    $shape = New-Object Drawing.Drawing2D.GraphicsPath
    $shape.AddArc(0, 0, $r, $r, 180, 90); $shape.AddArc($edge - $r, 0, $r, $r, 270, 90)
    $shape.AddArc($edge - $r, $edge - $r, $r, $r, 0, 90); $shape.AddArc(0, $edge - $r, $r, $r, 90, 90)
    $shape.CloseFigure()
    $g.FillPath((New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(28, 28, 30))), $shape)
    $pen = New-Object Drawing.Pen ([Drawing.Color]::FromArgb(32, 208, 160)), ([Math]::Max(1.5, $size * 0.09))
    $pen.LineJoin = 'Round'; $pen.StartCap = 'Round'; $pen.EndCap = 'Round'
    $line = (0.14, 0.54), (0.32, 0.54), (0.43, 0.26), (0.57, 0.76), (0.68, 0.54), (0.86, 0.54)
    $points = [Drawing.PointF[]]($line | ForEach-Object { New-Object Drawing.PointF ($_[0] * $size), ($_[1] * $size) })
    $g.DrawLines($pen, $points)
    $stream = New-Object IO.MemoryStream
    $bitmap.Save($stream, [Drawing.Imaging.ImageFormat]::Png)
    if ($size -eq 256) { $bitmap.Save("$PSScriptRoot\vitals.png") }
    $g.Dispose(); $bitmap.Dispose()
    , $stream.ToArray()
}
# ICO container: header, one directory entry per size, then the PNG data.
$out = New-Object IO.MemoryStream
$writer = New-Object IO.BinaryWriter $out
$writer.Write([uint16]0); $writer.Write([uint16]1); $writer.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $side = [byte]($sizes[$i] % 256)
    $writer.Write($side); $writer.Write($side); $writer.Write([uint16]0)
    $writer.Write([uint16]1); $writer.Write([uint16]32)
    $writer.Write([uint32]$images[$i].Length); $writer.Write([uint32]$offset)
    $offset += $images[$i].Length
}
foreach ($image in $images) { $writer.Write($image) }
[IO.File]::WriteAllBytes("$PSScriptRoot\vitals.ico", $out.ToArray())
