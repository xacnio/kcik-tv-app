# Builds the Windows setup of the desktop app: artifacts\KCIKTV_<version>_windows_<arch>_setup.exe
# (Inno Setup 6.6 or later: winget install JRSoftware.InnoSetup). The setup installs kciktv.exe, the captions and
# translation helpers with the libraries they load, and the licences.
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

function Get-VisualStudio {
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    & $vswhere -latest -products * -property installationPath
}

# ggml (in whisper.cpp and llama.cpp) builds for Arm only with clang: clang-cl through Ninja, in Visual Studio's
# x64-to-arm64 environment (its libraries, and its Ninja on the path).
function Use-ArmClang {
    $vs = Get-VisualStudio
    $vcvars = "$vs\VC\Auxiliary\Build\vcvarsall.bat"
    foreach ($line in (& cmd.exe /c "`"$vcvars`" x64_arm64 >nul && set")) {
        if ($line -match '^([^=]+)=(.*)$') { Set-Item "env:$($Matches[1])" $Matches[2] }
    }
    $clang = @("$vs\VC\Tools\Llvm\x64\bin\clang-cl.exe", "$env:ProgramFiles\LLVM\bin\clang-cl.exe") |
        Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $clang) { throw "No clang-cl: install Visual Studio's C++ Clang tools or LLVM." }
    $env:CMAKE_GENERATOR = 'Ninja'
    $env:CC_aarch64_pc_windows_msvc = $clang
    $env:CXX_aarch64_pc_windows_msvc = $clang
    # The cmake crate sets the C++ flags from these, in place of CMake's own (which have exceptions on).
    $env:CXXFLAGS_aarch64_pc_windows_msvc = '/EHsc'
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
$rustFlags = $env:RUSTFLAGS
if ($env:RUSTFLAGS -notmatch 'crt-static') { $env:RUSTFLAGS = "$env:RUSTFLAGS -C target-feature=+crt-static".Trim() }
Push-Location $root
try { Invoke-Native cargo @('build', '--release', '-p', 'kciktv-desktop', '--target', $rustTarget) } finally { Pop-Location }

# The helpers run apart from the app: captions (whisper.cpp, and sherpa-onnx's DLLs) and local translation
# (llama.cpp). whisper.cpp and llama.cpp link the DLL C runtime, so they are built with it, and its DLLs go next
# to them (Microsoft's app-local deployment). On Arm they build with clang (Use-ArmClang), and one that still
# doesn't is left out with a warning rather than holding the setup back.
$env:RUSTFLAGS = $rustFlags
if ($arm) { Use-ArmClang }
$helpers = @()
Push-Location $root
try {
    foreach ($helper in 'kciktv-captions', 'kciktv-translate') {
        try {
            Invoke-Native cargo @('build', '--release', '-p', $helper, '--features', 'engine', '--bin', $helper, '--target', $rustTarget)
            $helpers += $helper
        } catch {
            if (-not $arm) { throw }
            Write-Output "::warning::$helper did not build for $Arch, so the setup has no $helper. $_"
        }
    }
} finally { Pop-Location }

# What the setup installs.
$stage = "$root\target\package\KCIKTV"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force $stage, "$stage\licenses" | Out-Null
Copy-Item "$root\target\$rustTarget\release\kciktv.exe" $stage
Copy-Item "$root\LICENSE" "$stage\licenses\KCIKTV-MIT.txt"
$release = "$root\target\$rustTarget\release"
foreach ($helper in $helpers) { Copy-Item "$release\$helper.exe" $stage }
if ($helpers -contains 'kciktv-captions') {
    foreach ($dll in 'sherpa-onnx-c-api.dll', 'onnxruntime.dll') { Copy-Item "$release\$dll" $stage }
}
if ($helpers) {
    $vs = Get-VisualStudio
    $redist = Get-ChildItem "$vs\VC\Redist\MSVC\*\$Arch" -Directory | Sort-Object FullName | Select-Object -Last 1
    if (-not $redist) { throw "No Visual C++ redistributable files for $Arch under $vs" }
    foreach ($dll in 'msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll', 'vcomp140.dll') {
        $file = Get-ChildItem $redist.FullName -Recurse -Filter $dll | Where-Object { $_.DirectoryName -match 'VC14\d\.(CRT|OpenMP)$' } | Select-Object -First 1
        if (-not $file) { throw "$dll is not among the redistributable files in $($redist.FullName)" }
        Copy-Item $file.FullName $stage
    }
    Copy-Item "$root\apps\desktop\resources\THIRD-PARTY.txt" "$stage\licenses\THIRD-PARTY.txt"
}

$out = (Resolve-Path $Output).Path
Invoke-Native $iscc @('/Qp', "/DAppVersion=$version", "/DArch=$Arch", "/DSourceDir=$stage", "/DOutputDir=$out", "$root\apps\desktop\installer\kciktv.iss")
$setup = Join-Path $out "KCIKTV_${version}_windows_${Arch}_setup.exe"
if (-not (Test-Path $setup)) { throw "$setup was not made." }
Write-Output $setup
