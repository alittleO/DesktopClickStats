[CmdletBinding()]
param([ValidateRange(1, 3600)][int]$Seconds = 30)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

# 仅采样当前会话中的托盘进程，不修改优先级或工作集。
$session = (Get-Process -Id $PID).SessionId
$trays = @(Get-CimInstance -ClassName Win32_Process -Filter "Name='DesktopClickStats.exe' AND SessionId=$session" |
    Where-Object { $_.CommandLine -and $_.CommandLine -notmatch '(?:^|\s)"?--panel"?(?:\s|$)' } |
    ForEach-Object { Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue })
if ($trays.Count -ne 1) { throw '当前会话需恰好运行一个 DesktopClickStats 托盘进程。' }
$tray = $trays[0]
$cpu = $tray.TotalProcessorTime
$watch = [Diagnostics.Stopwatch]::StartNew()
$workingSet = 0.0
$privateBytes = 0.0
$handles = 0
for ($i = 0; $i -lt $Seconds; ++$i) {
    Start-Sleep -Seconds 1
    $tray.Refresh()
    if ($tray.HasExited) { throw '采样期间托盘进程已退出。' }
    $workingSet += $tray.WorkingSet64
    $privateBytes += $tray.PrivateMemorySize64
    $handles = [Math]::Max($handles, $tray.HandleCount)
}
$watch.Stop()
$elapsed = $watch.Elapsed.TotalSeconds
$used = $tray.TotalProcessorTime - $cpu
# CPU 百分比按一个逻辑处理器的容量计算。短时间读数可能低于系统计时精度。
[pscustomobject]@{
    ProcessId = $tray.Id
    ElapsedSeconds = [Math]::Round($elapsed, 2)
    CpuMilliseconds = [Math]::Round($used.TotalMilliseconds, 3)
    CpuPercentOfOneCore = [Math]::Round($used.TotalSeconds * 100 / $elapsed, 4)
    AverageWorkingSetMiB = [Math]::Round($workingSet / $Seconds / 1MB, 2)
    AveragePrivateMiB = [Math]::Round($privateBytes / $Seconds / 1MB, 2)
    PeakHandles = $handles
}
