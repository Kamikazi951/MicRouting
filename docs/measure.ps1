# Measures programs the way Task Manager shows them. Example:  .\measure.ps1 MicRouting
# Give several names to compare on the same PC:                .\measure.ps1 MicRouting,Discord
param([Parameter(Mandatory)][string[]]$Names, [int]$Seconds = 10)
$Names = $Names -split ',' | ForEach-Object Trim # powershell -File gives the whole list as one text
$cpus = (Get-CimInstance Win32_ComputerSystem).NumberOfLogicalProcessors
function Read-Use($name) {
    $all = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "Name LIKE '$name%'"
    [pscustomobject]@{ Count = @($all).Count; Ram = ($all | Measure-Object WorkingSetPrivate -Sum).Sum / 1MB; Cpu = ($all | Measure-Object PercentProcessorTime -Sum).Sum / 1e7 }
}
$before = @{}; foreach ($n in $Names) { $before[$n] = Read-Use $n }
$clock = [Diagnostics.Stopwatch]::StartNew(); Start-Sleep $Seconds; $spent = $clock.Elapsed.TotalSeconds
foreach ($n in $Names) {
    $now = Read-Use $n
    [pscustomobject]@{ Program = $n; Processes = $now.Count; 'RAM (MB)' = [math]::Round($now.Ram, 1); 'CPU (% of the PC)' = [math]::Round(($now.Cpu - $before[$n].Cpu) / $spent / $cpus * 100, 2) }
}
