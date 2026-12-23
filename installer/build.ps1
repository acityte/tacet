# Builds target\installer\TacetSetup-<version>.exe. Needs Rust and Inno Setup 6.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Split-Path $PSScriptRoot)

# Without this, the program contains the paths and the user name of the PC it was built on.
# RUSTFLAGS replaces the flags in .cargo\config.toml, so they are here too.
$env:RUSTFLAGS = "-C target-feature=+crt-static --remap-path-prefix=$env:USERPROFILE=home"
cargo build --release --locked --target x86_64-pc-windows-msvc --target-dir target\installer
if ($LASTEXITCODE) { throw 'The build failed' }
$program = "$PWD\target\installer\x86_64-pc-windows-msvc\release\tacet.exe"
$text = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($program))
if ($text -match [regex]::Escape($env:USERPROFILE)) { throw 'The program contains your user folder' }

$packages = (cargo metadata --format-version 1 --locked | ConvertFrom-Json).packages
$version = ($packages | Where-Object name -eq 'tacet').version
$windows = Split-Path ($packages | Where-Object name -eq 'windows').manifest_path
$rust = "$(rustc --print sysroot)\share\doc\rust\COPYRIGHT-library.html"

$inno = "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $inno) { throw 'Install Inno Setup first: winget install JRSoftware.InnoSetup' }
& $inno /Qp "/DVersion=$version" "/DProgram=$program" "/DOut=$PWD\target\installer" `
    "/DWindowsLicense=$windows\license-mit" "/DRustLicense=$rust" installer\tacet.iss
if ($LASTEXITCODE) { throw 'Inno Setup failed' }
Get-FileHash "target\installer\TacetSetup-$version.exe" | Select-Object Hash, Path | Format-List
