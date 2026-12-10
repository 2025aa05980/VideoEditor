# Windows: start the built app, watch for 20 s, and fail if it or any child
# process (WebView2, FFmpeg) has a TCP connection or UDP endpoint that is
# not loopback.
#   powershell -File scripts/no_network_smoke.ps1 -App "C:\...\framelark.exe"
param([Parameter(Mandatory = $true)][string]$App)
$p = Start-Process -FilePath $App -PassThru
$bad = @()
try {
  for ($i = 0; $i -lt 20; $i++) {
    Start-Sleep -Seconds 1
    if ($p.HasExited) { Write-Error "app exited early"; exit 1 }
    $all = Get-CimInstance Win32_Process
    $ids = @($p.Id)
    do {
      $before = $ids.Count
      $ids = @($ids + ($all | Where-Object { $ids -contains $_.ParentProcessId } | ForEach-Object { [int]$_.ProcessId })) | Select-Object -Unique
    } while ($ids.Count -gt $before)
    $tcp = Get-NetTCPConnection -ErrorAction SilentlyContinue | Where-Object { $ids -contains $_.OwningProcess -and $_.RemoteAddress -notin @('127.0.0.1', '::1', '0.0.0.0', '::') }
    $udp = Get-NetUDPEndpoint -ErrorAction SilentlyContinue | Where-Object { $ids -contains $_.OwningProcess -and $_.LocalAddress -notin @('127.0.0.1', '::1') }
    if ($tcp) { $bad += ($tcp | Format-Table -AutoSize | Out-String) }
    if ($udp) { $bad += ($udp | Format-Table -AutoSize | Out-String) }
  }
} finally {
  Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
}
if ($bad.Count -gt 0) { $bad | Select-Object -Unique | Write-Output; Write-Error "network activity seen"; exit 1 }
Write-Output "no network connections in 20 s"
