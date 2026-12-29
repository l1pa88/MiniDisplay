param([switch]$Remove)
$ErrorActionPreference='Stop'
$exe=Join-Path $PSScriptRoot 'MiniDisplay2.exe'
$config=Join-Path $PSScriptRoot 'MiniDisplayMonitor.settings.json'
if (!$Remove -and !(Test-Path -LiteralPath $config)) {
    $id=''
    try {
        $net=Get-NetAdapter -Physical | Where-Object Status -eq Up |
            Sort-Object @{Expression={$_.MediaType -eq '802.3'};Descending=$true},@{Expression={$_.ReceiveLinkSpeed};Descending=$true} | Select-Object -First 1
        $id=[string]$net.InterfaceGuid
    } catch {}
    $settings=@{ExpectedGpu='';NetworkInterfaceId=$id;Weather=@{Enabled=$false;Location='';Latitude=$null;Longitude=$null}
        Display=@{Brightness=70;DimBrightness=1;DimAfterSeconds=600;FadeSeconds=20}}
    [IO.File]::WriteAllText($config,($settings|ConvertTo-Json -Depth 4),[Text.UTF8Encoding]::new($false))
}
$task=Get-ScheduledTask -TaskPath '\' -TaskName MiniDisplay -ErrorAction SilentlyContinue
if ($task) {
    if ($task.Actions.Count -ne 1 -or $task.Actions[0].Execute -ne $exe) { throw 'Existing MiniDisplay task belongs to another installation' }
    if ($Remove) {Unregister-ScheduledTask -TaskName MiniDisplay -TaskPath '\' -Confirm:$false}
} elseif (!$Remove) {
    $user=[Security.Principal.WindowsIdentity]::GetCurrent().Name
    $action=New-ScheduledTaskAction -Execute $exe -Argument '--minimized' -WorkingDirectory $PSScriptRoot
    $trigger=New-ScheduledTaskTrigger -AtLogOn -User $user
    $principal=New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Limited
    $settings=New-ScheduledTaskSettingsSet -ExecutionTimeLimit ([TimeSpan]::Zero) -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
    Register-ScheduledTask -TaskName MiniDisplay -Action $action -Trigger $trigger -Principal $principal -Settings $settings | Out-Null
}
