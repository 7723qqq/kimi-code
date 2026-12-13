param(
  [string]$Out = "",
  [int]$ClickX = -1,
  [int]$ClickY = -1,
  [string]$TypeText = "",
  [int]$DelayMs = 800
)
$ErrorActionPreference = 'Stop'
if ($Out -eq "") {
  $Out = Join-Path $env:TEMP ("kimi-shot-{0}.png" -f (Get-Date -Format "yyyyMMdd_HHmmss"))
}
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing

$savedClipboard = $null
$hasSavedClipboard = $false
try {
  $hasSavedClipboard = [System.Windows.Forms.Clipboard]::ContainsText()
  if ($hasSavedClipboard) {
    $savedClipboard = [System.Windows.Forms.Clipboard]::GetText()
  }
  if ($ClickX -ge 0) {
    [System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point($ClickX, $ClickY)
    Start-Sleep -Milliseconds 150
    [System.Windows.Forms.SendKeys]::SendWait("{CLICK}")
    Start-Sleep -Milliseconds $DelayMs
  }
  if ($TypeText -ne "") {
    Set-Clipboard -Value $TypeText
    Start-Sleep -Milliseconds 150
    [System.Windows.Forms.SendKeys]::SendWait("^v")
    Start-Sleep -Milliseconds $DelayMs
  }
  Start-Sleep -Milliseconds 400
  $bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $bmp = New-Object System.Drawing.Bitmap($bounds.Width, $bounds.Height)
  try {
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    try {
      $g.CopyFromScreen($bounds.Left, $bounds.Top, 0, 0, $bmp.Size)
    } finally {
      $g.Dispose()
    }
    $bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
  } finally {
    $bmp.Dispose()
  }
  Write-Output "saved $Out $($bounds.Width)x$($bounds.Height)"
} finally {
  if ($hasSavedClipboard) {
    [System.Windows.Forms.Clipboard]::SetText($savedClipboard)
  }
}
