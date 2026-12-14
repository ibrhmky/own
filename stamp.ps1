# Stamp icon + version resources onto the built executables.
param([string]$Version = "0.3.0")
$ErrorActionPreference = "Stop"
$root = "C:\Work Related\WeWorkRem\Hack\own"
$rcedit = "C:\Tools\rcedit-x64.exe"
$icon = "$root\assets\own.ico"

$targets = @{
    "own.exe"           = "own - profile manager (CLI)"
    "own-app.exe"       = "own - anti-detect browser profiles"
    "own-mcp.exe"       = "own - MCP server"
    "own-setup.exe"     = "own - installer"
    "own-uninstall.exe" = "own - uninstaller"
}

foreach ($name in $targets.Keys) {
    $exe = Join-Path "$root\target\release" $name
    if (-not (Test-Path $exe)) { continue }
    & $rcedit $exe `
        --set-icon $icon `
        --set-file-version $Version `
        --set-product-version $Version `
        --set-version-string "ProductName" "own" `
        --set-version-string "FileDescription" $targets[$name] `
        --set-version-string "LegalCopyright" "MIT - see LICENSE" `
        --set-version-string "OriginalFilename" $name | Out-Null
    $v = (Get-Item $exe).VersionInfo
    "{0}  {1}  {2}" -f $name, $v.FileVersion, $v.FileDescription
}
