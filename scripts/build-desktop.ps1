# Builds the Windows portable zip of the desktop app: kciktv.exe and its licence.
param(
    [string]$Cache = "$env:LOCALAPPDATA\KCIKTV\build-cache",
    [string]$Output = (Join-Path $PSScriptRoot '..\artifacts'),
    [ValidateSet('x64', 'arm64')]
    [string]$Arch = 'x64'
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path

$arm = $Arch -eq 'arm64'
$rustTarget = if ($arm) { 'aarch64-pc-windows-msvc' } else { 'x86_64-pc-windows-msvc' }

function Invoke-Native([string]$exe, [string[]]$arguments) {
    & $exe @arguments
    if ($LASTEXITCODE -ne 0) { throw "$exe failed ($LASTEXITCODE)" }
}

New-Item -ItemType Directory -Force $Cache, $Output | Out-Null

# Static CRT so VCRUNTIME140.dll is not required.
if ($env:RUSTFLAGS -notmatch 'crt-static') { $env:RUSTFLAGS = "$env:RUSTFLAGS -C target-feature=+crt-static".Trim() }
Push-Location $root
try { Invoke-Native cargo @('build', '--release', '-p', 'kciktv-desktop', '--target', $rustTarget) } finally { Pop-Location }

$version = (Select-String -Path "$root\Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$stage = "$root\target\package\KCIKTV"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force $stage, "$stage\licenses" | Out-Null
Copy-Item "$root\target\$rustTarget\release\kciktv.exe" $stage
Copy-Item "$root\LICENSE" "$stage\licenses\KCIKTV-MIT.txt"

$zipPath = Join-Path (Resolve-Path $Output) "KCIKTV_${version}_$Arch.zip"
if (Test-Path $zipPath) { Remove-Item $zipPath }
Compress-Archive -Path $stage -DestinationPath $zipPath -CompressionLevel Optimal
Write-Output $zipPath
