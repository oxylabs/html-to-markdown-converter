# Turns on Microsoft Defender's real-time scanning on a GitHub-hosted Windows runner, so the
# steps after it run as on a normal Windows computer, where Defender scans each file as it is
# opened. GitHub's Windows images scan no files: real-time scanning is off, and C:\ and D:\ are
# excluded.
$ErrorActionPreference = 'Stop'
Set-MpPreference -DisableRealtimeMonitoring $false -DisableIOAVProtection $false -DisableBehaviorMonitoring $false -DisableScriptScanning $false -DisableArchiveScanning $false
$excluded = (Get-MpPreference).ExclusionPath
if ($excluded) { Remove-MpPreference -ExclusionPath $excluded }
foreach ($i in 1..30) {
  $status = Get-MpComputerStatus
  if ($status.RealTimeProtectionEnabled -and $status.OnAccessProtectionEnabled -and -not (Get-MpPreference).ExclusionPath) { break }
  Start-Sleep -Seconds 2
}
Get-MpComputerStatus | Format-List AMRunningMode, RealTimeProtectionEnabled, OnAccessProtectionEnabled, IoavProtectionEnabled
Get-MpPreference | Format-List DisableRealtimeMonitoring, ExclusionPath
if (-not ($status.RealTimeProtectionEnabled -and $status.OnAccessProtectionEnabled) -or (Get-MpPreference).ExclusionPath) {
  Write-Error "real-time scanning could not be turned on"
  exit 1
}
