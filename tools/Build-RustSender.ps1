$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot
$out=Join-Path $root 'build\rust-native'
New-Item -ItemType Directory -Force $out | Out-Null
$deps=Join-Path $root '.local\cpu-deps'
$dll=Join-Path $deps 'lhm\LibreHardwareMonitorLib.dll'
$assembly=[Reflection.Assembly]::LoadFrom($dll)
foreach ($module in 'IntelMSR','LpcIO') {
    $modulePath=Join-Path $deps "$module.bin"
    $stream=$assembly.GetManifestResourceStream("LibreHardwareMonitor.Resources.PawnIo.$module.bin")
    try {
        $buffer=New-Object IO.MemoryStream
        $stream.CopyTo($buffer)
        [IO.File]::WriteAllBytes($modulePath,$buffer.ToArray())
    } finally { $stream.Dispose() }
}
Copy-Item "$deps\LibreHardwareMonitor-LICENSE.txt" $out -Force
& "$PSScriptRoot\Rust.ps1" build --release --bin ThemeTransfer --bin MiniDisplay2
if ($LASTEXITCODE) {throw 'Rust build failed'}
Copy-Item "$root\rust\target\release\ThemeTransfer.exe" $out -Force
Copy-Item "$root\rust\target\release\MiniDisplay2.exe" $out -Force
