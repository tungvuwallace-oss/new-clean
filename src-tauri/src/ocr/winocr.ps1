# BIZZTALK - built-in OCR on Windows 10/11 (Windows.Media.Ocr), run with:
#   powershell.exe -NoProfile -ExecutionPolicy Bypass -File winocr.ps1 <file> image|pdf
# Prints JSON {"vi": bool, "pages": ["text", ...], "error": string|null}.
# Runs on-device; needs Windows PowerShell 5.1 (ships with Windows).
param([string]$Path, [string]$Mode = "image")
$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$maxPages = 20
$vi = $false
$pages = New-Object System.Collections.Generic.List[string]
function Done($err) {
  $o = @{ vi = $vi; pages = [string[]]$pages.ToArray(); error = $err }
  [Console]::Out.Write((ConvertTo-Json -InputObject $o -Compress))
  exit 0
}
try {
  Add-Type -AssemblyName System.Runtime.WindowsRuntime
  $methods = [System.WindowsRuntimeSystemExtensions].GetMethods()
  $asTaskOp = ($methods | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]
  $asTaskAct = ($methods | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncAction' })[0]
  function Await($op, [Type]$t) { $task = $asTaskOp.MakeGenericMethod($t).Invoke($null, @($op)); $task.Wait(-1) | Out-Null; $task.Result }
  function AwaitAction($op) { $task = $asTaskAct.Invoke($null, @($op)); $task.Wait(-1) | Out-Null }
  [void][Windows.Storage.StorageFile, Windows.Storage, ContentType = WindowsRuntime]
  [void][Windows.Media.Ocr.OcrEngine, Windows.Foundation, ContentType = WindowsRuntime]
  [void][Windows.Graphics.Imaging.BitmapDecoder, Windows.Graphics, ContentType = WindowsRuntime]
  [void][Windows.Data.Pdf.PdfDocument, Windows.Data.Pdf, ContentType = WindowsRuntime]
  [void][Windows.Storage.Streams.InMemoryRandomAccessStream, Windows.Storage.Streams, ContentType = WindowsRuntime]

  $lang = New-Object Windows.Globalization.Language 'vi'
  if ([Windows.Media.Ocr.OcrEngine]::IsLanguageSupported($lang)) {
    $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromLanguage($lang); $vi = $true
  } else {
    $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()
  }
  if ($null -eq $engine) { Done "noengine" }
  $max = [Windows.Media.Ocr.OcrEngine]::MaxImageDimension

  function Recognise($stream) {
    $dec = Await ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])
    $w = $dec.OrientedPixelWidth; $h = $dec.OrientedPixelHeight
    $s = [Math]::Min(1.0, $max / [Math]::Max([Math]::Max($w, $h), 1))
    $tr = New-Object Windows.Graphics.Imaging.BitmapTransform
    $tr.ScaledWidth = [uint32][Math]::Floor($dec.PixelWidth * $s)
    $tr.ScaledHeight = [uint32][Math]::Floor($dec.PixelHeight * $s)
    $bmp = Await ($dec.GetSoftwareBitmapAsync([Windows.Graphics.Imaging.BitmapPixelFormat]::Bgra8, [Windows.Graphics.Imaging.BitmapAlphaMode]::Premultiplied, $tr, [Windows.Graphics.Imaging.ExifOrientationMode]::RespectExifOrientation, [Windows.Graphics.Imaging.ColorManagementMode]::DoNotColorManage)) ([Windows.Graphics.Imaging.SoftwareBitmap])
    $res = Await ($engine.RecognizeAsync($bmp)) ([Windows.Media.Ocr.OcrResult])
    $sb = New-Object System.Text.StringBuilder
    $prevBottom = $null; $prevH = 0
    foreach ($line in $res.Lines) {
      if ($line.Words.Count -eq 0) { continue }
      $r = $line.Words[0].BoundingRect
      if ($null -ne $prevBottom -and ($r.Y - $prevBottom) -gt ([Math]::Max($prevH, $r.Height) * 1.2)) { [void]$sb.Append("`n") }
      [void]$sb.Append($line.Text).Append("`n")
      $prevBottom = $r.Y + $r.Height; $prevH = $r.Height
    }
    return $sb.ToString().Trim()
  }

  $file = Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync($Path)) ([Windows.Storage.StorageFile])
  if ($Mode -eq "pdf") {
    $doc = Await ([Windows.Data.Pdf.PdfDocument]::LoadFromFileAsync($file)) ([Windows.Data.Pdf.PdfDocument])
    $n = [Math]::Min([int]$doc.PageCount, $maxPages)
    for ($i = 0; $i -lt $n; $i++) {
      $page = $doc.GetPage([uint32]$i)
      $opts = New-Object Windows.Data.Pdf.PdfPageRenderOptions
      $scale = [Math]::Min(3.0, 2400 / [Math]::Max([Math]::Max($page.Size.Width, $page.Size.Height), 1))
      $opts.DestinationWidth = [uint32]($page.Size.Width * $scale)
      $mem = New-Object Windows.Storage.Streams.InMemoryRandomAccessStream
      AwaitAction ($page.RenderToStreamAsync($mem, $opts))
      $pages.Add((Recognise $mem))
      $page.Dispose()
    }
  } else {
    $stream = Await ($file.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream])
    $pages.Add((Recognise $stream))
  }
  Done $null
} catch {
  Done ($_.Exception.Message)
}
