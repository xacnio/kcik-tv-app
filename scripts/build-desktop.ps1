# Builds the Windows setup of the desktop app: artifacts\KCIKTV_<version>_windows_<arch>_setup.exe
# (Inno Setup 6.6 or later: winget install JRSoftware.InnoSetup). The setup installs kciktv.exe and its licence.
param(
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

$iscc = (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source
if (-not $iscc) {
    $iscc = @("${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") |
        Where-Object { Test-Path $_ } | Select-Object -First 1
}
if (-not $iscc) { throw 'Inno Setup 6 (ISCC.exe) is not installed: winget install JRSoftware.InnoSetup' }

$version = (Select-String -Path "$root\Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw "The version in Cargo.toml is '$version', not three numbers." }

New-Item -ItemType Directory -Force $Output | Out-Null

# Static CRT so VCRUNTIME140.dll is not required.
if ($env:RUSTFLAGS -notmatch 'crt-static') { $env:RUSTFLAGS = "$env:RUSTFLAGS -C target-feature=+crt-static".Trim() }
Push-Location $root
try { Invoke-Native cargo @('build', '--release', '-p', 'kciktv-desktop', '--target', $rustTarget) } finally { Pop-Location }

# What the setup installs.
$stage = "$root\target\package\KCIKTV"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force $stage, "$stage\licenses" | Out-Null
Copy-Item "$root\target\$rustTarget\release\kciktv.exe" $stage
Copy-Item "$root\LICENSE" "$stage\licenses\KCIKTV-MIT.txt"

$out = (Resolve-Path $Output).Path
Invoke-Native $iscc @('/Qp', "/DAppVersion=$version", "/DArch=$Arch", "/DSourceDir=$stage", "/DOutputDir=$out", "$root\apps\desktop\installer\kciktv.iss")
$setup = Join-Path $out "KCIKTV_${version}_windows_${Arch}_setup.exe"
if (-not (Test-Path $setup)) { throw "$setup was not made." }
Write-Output $setup
