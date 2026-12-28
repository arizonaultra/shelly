# Runs cargo with the compiler of Visual Studio and the Windows SDK in .sdk (nuget: Microsoft.Windows.SDK.CPP and .x64).
#   .\cargo.ps1 build --release -p smooth-shell    ->  target\release\shelly.exe
#   .\cargo.ps1 test --workspace
$sdk = Join-Path $PSScriptRoot '.sdk'
$kit = '10.0.26100.0'
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -prerelease -products * -property installationPath
$vc = (Get-ChildItem "$vs\VC\Tools\MSVC" | Sort-Object Name | Select-Object -Last 1).FullName
$env:VCINSTALLDIR = "$vs\VC\"
$env:VCToolsInstallDir = "$vc\"
$env:VSCMD_ARG_TGT_ARCH = 'x64'
$env:LIB = "$vc\lib\x64;$sdk\b\c\um\x64;$sdk\b\c\ucrt\x64"
$env:INCLUDE = "$vc\include;" + ((@('ucrt', 'um', 'shared', 'winrt') | ForEach-Object { "$sdk\a\c\Include\$kit\$_" }) -join ';')
$env:RC_PATH = "$sdk\a\c\bin\$kit\x64\rc.exe"
$env:PATH = "$vc\bin\HostX64\x64;$sdk\a\c\bin\$kit\x64;$env:USERPROFILE\.cargo\bin;$env:PATH"
# Messages of the program name source files; where those lie on this computer is nobody's business.
$env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE\.cargo=cargo --remap-path-prefix=$env:USERPROFILE\.rustup=rustup --remap-path-prefix=$PSScriptRoot=."
Push-Location $PSScriptRoot
try { & cargo @args } finally { Pop-Location }
exit $LASTEXITCODE
