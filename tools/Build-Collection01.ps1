# Generate native themes, editable projects and three contact sheets without USB access.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$old = $env:MD_COLLECTION
try {
    $env:MD_COLLECTION = Join-Path $root 'build\Collection01'
    & "$PSScriptRoot\Rust.ps1" @('test','--release','-q','--bin','MiniDisplay2','collection_one','--','--ignored','--nocapture')
    if ($LASTEXITCODE) { throw 'Collection build failed' }
    $dir = $env:MD_COLLECTION
    if ((Get-ChildItem "$dir\Projects\*.mdtheme").Count -ne 12) { throw 'Expected 12 themes' }
    Compress-Archive -Path "$dir\Projects\*.mdtheme","$dir\Collection.png" -DestinationPath "$dir\MiniDisplay-Collection-01.zip" -Force
} finally {
    $env:MD_COLLECTION = $old
}
