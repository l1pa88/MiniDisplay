$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
if (Test-Path "$root\.local\cargo\bin\cargo.exe") {
    $env:RUSTUP_HOME = "$root\.local\rustup"
    $env:CARGO_HOME = "$root\.local\cargo"
    $env:PATH = "$env:CARGO_HOME\bin;$env:PATH"
}
Push-Location "$root\rust"
try {
    cargo @args
    exit $LASTEXITCODE
} finally {
    Pop-Location
}
