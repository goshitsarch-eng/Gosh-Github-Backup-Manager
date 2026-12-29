# Build the Rust binary and create a portable ZIP for Windows.
# Usage: pwsh ./scripts/package-windows.ps1 [-Target x86_64-pc-windows-msvc]
param(
    [string]$Target = ""
)
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

if ($Target) {
    cargo build --release --locked -p gosh-app --target $Target
    if ($LASTEXITCODE -ne 0) { throw "The build failed" }
    $bin = "target/$Target/release/gosh-github-backup-manager.exe"
    $arch = $Target.Split("-")[0]
} else {
    cargo build --release --locked -p gosh-app
    if ($LASTEXITCODE -ne 0) { throw "The build failed" }
    $bin = "target/release/gosh-github-backup-manager.exe"
    $arch = $env:PROCESSOR_ARCHITECTURE
}

$version = (Select-String -Path Cargo.toml -Pattern '^version = "([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$stage = "target/portable/GoshGitHubBackupManager-$version-$arch"
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item $bin $stage
Copy-Item README.md, LICENSE $stage
# The texts of the licenses of everything that is in the program.
$licenseTarget = if ($Target) { @($Target) } else { @() }
python scripts/licenses.py "$stage/licenses" @licenseTarget
if ($LASTEXITCODE -ne 0) { throw "The licenses could not be collected" }
$zip = "target/GoshGitHubBackupManager-$version-windows-$arch-portable.zip"
Compress-Archive -Path "$stage/*" -DestinationPath $zip -Force
Write-Host "Portable ZIP: $zip"
