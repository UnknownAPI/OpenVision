# Renders the OCR verification lines (fixtures/pretrained, M6.5): text lines
# with a known truth, in several fonts, sizes and contrasts, as PNG files in
# <cache>/text-lines with truth.json. Windows only (System.Drawing with GDI+);
# the images are generated, never committed.
#
#   pwsh -File fixtures/pretrained/make_text_lines.ps1 [-Cache <dir>]
param([string]$Cache = (Join-Path $PSScriptRoot 'cache'))

Add-Type -AssemblyName System.Drawing
$out = Join-Path $Cache 'text-lines'
New-Item -ItemType Directory -Force $out | Out-Null

$lines = @(
  'LOT 2026-12-11 A',
  'SN: 4F7K-22891',
  'EXP 03/2028',
  'Part No. 7731-0042-B',
  'Batch 0815 Line 3',
  'Made in France',
  '24V DC 2.5A',
  'QTY: 1200 PCS',
  'Ref. OV-6.5/42',
  'ISO 9001:2015',
  'The quick brown fox jumps over the lazy dog',
  'Torque 12 Nm +/- 0.5',
  'Inspection passed',
  'Serial 000183745',
  'Use before 2027-06-30',
  'Weight: 2.75 kg',
  'Voltage 230 V ~ 50 Hz',
  'Do not stack',
  'Order #A-55219',
  'Temperature max 85 C'
)
$fonts = @('Arial', 'Consolas', 'Times New Roman', 'Segoe UI', 'Courier New')
$heights = @(32, 48, 64)
$truth = @()
# Clean lines, then the same texts degraded: "moderate" is 28 pixels high
# with a contrast of 110 grey levels and uniform noise of ±20; "severe" is
# 24 pixels high, 55 grey levels, noise ±40 (a fixed seed keeps them
# reproducible).
$random = New-Object System.Random(6505)
for ($n = 0; $n -lt 3 * $lines.Count; $n++) {
  $i = $n % $lines.Count
  $level = @('clean', 'moderate', 'severe')[[Math]::Floor($n / $lines.Count)]
  $degraded = $level -ne 'clean'
  $text = $lines[$i]
  $font = $fonts[($i + [int]$degraded) % $fonts.Count]
  $height = if ($level -eq 'severe') { 24 } elseif ($degraded) { 28 } else { $heights[$i % $heights.Count] }
  $inverted = ($i % 4) -eq 3
  $size = [single]($height * 0.55)
  $f = New-Object System.Drawing.Font($font, $size, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
  $probe = New-Object System.Drawing.Bitmap(1, 1)
  $g = [System.Drawing.Graphics]::FromImage($probe)
  $measured = $g.MeasureString($text, $f)
  $g.Dispose(); $probe.Dispose()
  $width = [int][Math]::Ceiling($measured.Width) + [int]($height * 0.5)
  $bitmap = New-Object System.Drawing.Bitmap($width, $height, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
  $g = [System.Drawing.Graphics]::FromImage($bitmap)
  $g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
  if ($inverted) { $bg = [System.Drawing.Color]::FromArgb(40, 44, 52); $fg = [System.Drawing.Color]::FromArgb(235, 235, 225) }
  else { $bg = [System.Drawing.Color]::FromArgb(238, 236, 228); $fg = [System.Drawing.Color]::FromArgb(20, 20, 30) }
  if ($level -eq 'moderate') { $bg = [System.Drawing.Color]::FromArgb(175, 175, 170); $fg = [System.Drawing.Color]::FromArgb(65, 65, 70) }
  if ($level -eq 'severe') { $bg = [System.Drawing.Color]::FromArgb(150, 150, 145); $fg = [System.Drawing.Color]::FromArgb(95, 95, 100) }
  $g.Clear($bg)
  $brush = New-Object System.Drawing.SolidBrush($fg)
  $y = ($height - $measured.Height) / 2
  $g.DrawString($text, $f, $brush, [single]($height * 0.25), [single]$y)
  $g.Dispose(); $brush.Dispose(); $f.Dispose()
  if ($degraded) {
    for ($y = 0; $y -lt $height; $y++) {
      for ($x = 0; $x -lt $width; $x++) {
        $p = $bitmap.GetPixel($x, $y)
        $d = if ($level -eq 'severe') { $random.Next(-40, 41) } else { $random.Next(-20, 21) }
        $v = [Math]::Max(0, [Math]::Min(255, [int]$p.R + $d))
        $bitmap.SetPixel($x, $y, [System.Drawing.Color]::FromArgb($v, $v, $v))
      }
    }
  }
  $name = 'line_{0:D2}.png' -f $n
  $bitmap.Save((Join-Path $out $name), [System.Drawing.Imaging.ImageFormat]::Png)
  $bitmap.Dispose()
  $truth += [ordered]@{ file = $name; text = $text; font = $font; height = $height; inverted = $inverted; level = $level }
}
$truth | ConvertTo-Json | Set-Content -Encoding utf8 (Join-Path $out 'truth.json')
Write-Output "$($truth.Count) lines in $out"
