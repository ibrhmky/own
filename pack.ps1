# Stage a shippable tree and build the single-file installer.
param([string]$Version = "0.2.0")
$ErrorActionPreference = "Stop"
$root = "C:\Work Related\WeWorkRem\Hack\own"
if (-not (Test-Path "C:\Tools\rcedit-x64.exe")) {
    New-Item -ItemType Directory -Force "C:\Tools" | Out-Null
    Write-Host "fetching rcedit (icon/version stamping)"
    Invoke-WebRequest "https://github.com/electron/rcedit/releases/latest/download/rcedit-x64.exe" -OutFile "C:\Tools\rcedit-x64.exe" -UseBasicParsing
}
pwsh -NoProfile -File "$root\stamp.ps1" -Version $Version
$name = "own-$Version-win64"
$stage = Join-Path $root "dist\$name"
Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$stage\engine" | Out-Null
Copy-Item "$root\assets" "$stage\assets" -Recurse -Force | Out-Null

Copy-Item "$root\pack-run.cmd" "$stage\run.cmd" -Force
Copy-Item "$root\target\release\own.exe", "$root\target\release\own-app.exe",
          "$root\target\release\own-mcp.exe", "$root\target\release\own-uninstall.exe" $stage -Force
robocopy "$root\engine\orbita-browser-158" "$stage\engine\orbita-browser-158" /E /NFL /NDL /NJH /NJS /MT:16 | Out-Null

# integrity pin: the two files that matter if the engine is swapped
$ver = (Get-ChildItem "$stage\engine\orbita-browser-158" -Directory | Where-Object { $_.Name -match '^\d+\.' } | Select-Object -First 1).Name
$files = @("orbita-browser-158\chrome.exe", "orbita-browser-158\$ver\chrome.dll")
$lines = foreach ($f in $files) {
    $h = (Get-FileHash (Join-Path "$stage\engine" $f) -Algorithm SHA256).Hash.ToLower()
    "$h  $f"
}
$lines | Set-Content "$stage\engine\engine.sha256" -Encoding ascii

@"
own $Version - anti-detect profile manager

Own code: manager, fingerprint schema, licence server, launcher, MCP server, UI.
Engine: an unmodified Orbita build (Chromium 158 fork) shipped in engine\,
driven through its own key exchange. Chromium is BSD-3; the Orbita patches and
the build belong to Gologin LLC. Hashes of the pinned engine files are in
engine\engine.sha256; a swap is reported at launch.

No account, no GoLogin installation required.
"@ | Set-Content "$stage\NOTICE.txt" -Encoding utf8

$zip = Join-Path $root "dist\$name.zip"
Remove-Item $zip -Force -ErrorAction SilentlyContinue
Add-Type -AssemblyName System.IO.Compression.FileSystem
[System.IO.Compression.ZipFile]::CreateFromDirectory($stage, $zip, [System.IO.Compression.CompressionLevel]::Fastest, $false)

# single-file installer: setup exe + zip + "OWNSETUP" + length, read back by own-setup
$setup = Join-Path $root "dist\own-$Version-setup.exe"
Remove-Item $setup -Force -ErrorAction SilentlyContinue
$out = [IO.File]::Create($setup)
$src = [IO.File]::OpenRead("$root\target\release\own-setup.exe")
$src.CopyTo($out)
$src.Dispose()
$z = [IO.File]::OpenRead($zip)
$z.CopyTo($out)
$z.Dispose()
$len = [BitConverter]::GetBytes([int64](Get-Item $zip).Length)
$out.Write([Text.Encoding]::ASCII.GetBytes("OWNSETUP"), 0, 8)
$out.Write($len, 0, 8)
$out.Dispose()

"staged $((Get-ChildItem $stage -Recurse -File | Measure-Object).Count) files"
"zip:    $zip  $([math]::Round((Get-Item $zip).Length/1MB)) MB"
"setup:  $setup  $([math]::Round((Get-Item $setup).Length/1MB)) MB"

# unsigned elsewhere, so publish hashes for verification
$sums = Join-Path $root "dist\SHA256SUMS.txt"
$lines2 = foreach ($f in @($setup, $zip)) {
    "{0}  {1}" -f (Get-FileHash $f -Algorithm SHA256).Hash.ToLower(), (Split-Path $f -Leaf)
}
$lines2 | Set-Content $sums -Encoding ascii
"sums:   $sums"






