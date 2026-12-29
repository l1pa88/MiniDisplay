param([string]$Compiler='ISCC.exe')
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot
$deps=Join-Path $root '.local\cpu-deps'
New-Item -ItemType Directory -Force $deps | Out-Null
$zip="$deps\LibreHardwareMonitor-0.9.6.zip"
if (!(Test-Path $zip)) {
    Invoke-WebRequest -UseBasicParsing -Uri 'https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases/download/v0.9.6/LibreHardwareMonitor.zip' -OutFile $zip
}
if ((Get-FileHash $zip).Hash -ne '086D9F1B5A99E643EDC2CFAAAC16051685B551E4C5AC0B32A57C58C0E529C001') { throw 'LibreHardwareMonitor hash mismatch' }
Expand-Archive -LiteralPath $zip -DestinationPath "$deps\lhm" -Force
Copy-Item "$root\assets\LibreHardwareMonitor-LICENSE.txt" $deps -Force
& "$PSScriptRoot\Build-RustSender.ps1"
& "$PSScriptRoot\Build-Collection01.ps1"
& "$PSScriptRoot\Rust.ps1" test --release --locked
if ($LASTEXITCODE) {throw 'Tests failed'}
& $Compiler "$PSScriptRoot\MiniDisplay.iss"
if ($LASTEXITCODE) {throw 'Setup failed'}
