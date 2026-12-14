# Builds Vitals and its installer with the compiler that ships with Windows, then runs the tests if they are here.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$csc = "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
$common = '/nologo', '/warnaserror', '/platform:x64', '/r:System.Drawing.dll', '/r:System.Windows.Forms.dll'
New-Item -ItemType Directory -Force bin, dist | Out-Null
if (-not (Test-Path assets\vitals.ico)) { & assets\make-icon.ps1 }

& $csc $common /optimize /target:winexe /win32icon:assets\vitals.ico /resource:assets\vitals.ico,vitals.ico /out:bin\Vitals.exe src\*.cs
if ($LASTEXITCODE) { throw 'build failed (is Vitals still running? Quit it first)' }

& $csc $common /optimize /target:winexe /win32icon:assets\vitals.ico /resource:bin\Vitals.exe,Vitals.exe /resource:assets\vitals.png,vitals.png /out:dist\VitalsSetup.exe installer\*.cs
if ($LASTEXITCODE) { throw 'installer build failed' }

$cargo = "$env:USERPROFILE\.cargo\bin\cargo.exe"
if (Test-Path $cargo) {
    Push-Location rust
    & $cargo test --release --offline --quiet -- --test-threads=1
    if ($LASTEXITCODE) { throw 'Rust tests failed' }
    & $cargo build --release --offline --quiet
    if ($LASTEXITCODE) { throw 'Rust build failed' }
    Pop-Location
    # The same installer, carrying the Rust exe instead.
    & $csc $common /optimize /target:winexe /win32icon:assets\vitals.ico /resource:rust\target\release\vitals.exe,Vitals.exe /resource:assets\vitals.png,vitals.png /out:dist\VitalsRustSetup.exe installer\*.cs
    if ($LASTEXITCODE) { throw 'Rust installer build failed' }
}

# The tests are not part of the published source.
if (-not (Test-Path tests)) { return }

$logic = 'src\Sensors.cs', 'src\Pdh.cs', 'src\Gpu.cs', 'src\Placement.cs', 'src\Look.cs', 'src\Ranking.cs', 'src\Processes.cs', 'src\SystemInfo.cs', 'installer\Choice.cs'
& $csc $common /out:bin\Tests.exe $logic tests\Tests.cs
if ($LASTEXITCODE) { throw 'test build failed' }
& bin\Tests.exe
if ($LASTEXITCODE) { throw 'tests failed' }

# Window behaviour of the C# app, on an invisible desktop so nothing appears on screen.
& $csc $common /out:bin\UiTests.exe tests\UiTests.cs
if ($LASTEXITCODE) { throw 'window test build failed' }
& bin\UiTests.exe bin\Vitals.exe
if ($LASTEXITCODE) { throw 'window tests failed' }
