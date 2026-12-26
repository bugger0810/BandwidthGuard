@echo off
REM ===========================================================================
REM  BandwidthGuard (Rust) - one-click build
REM  Creates target\release\BandwidthGuard.exe and installer\Output\*.exe (setup).
REM
REM  Requirements:
REM    - Rust 1.75+ with the MSVC toolchain (https://rustup.rs)
REM    - Visual Studio Build Tools (C++ linker) - standard for the MSVC toolchain
REM    - Inno Setup 6.3+ (https://jrsoftware.org/isdl.php) - only for setup.exe
REM ===========================================================================
setlocal
cd /d "%~dp0"

echo.
echo [1/4] Building the release executable ...
cargo build --release || goto :error
if not exist "target\release\BandwidthGuard.exe" goto :error

echo.
echo [2/4] Copying the WinDivert driver next to the executable ...
copy /Y "assets\windivert\WinDivert.dll" "target\release\" >nul || goto :error
copy /Y "assets\windivert\WinDivert64.sys" "target\release\" >nul || goto :error

echo.
echo [3/4] Running tests ...
cargo test --release --quiet --features no-resource || goto :error

echo.
echo [4/4] Building the setup with Inno Setup ...
for /f "tokens=2 delims== " %%v in ('findstr /b "version = " Cargo.toml') do set "VERSION=%%~v"
set "VERSION=%VERSION:"=%"

set "ISCC="
if exist "%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe" set "ISCC=%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe"
if exist "%ProgramFiles%\Inno Setup 6\ISCC.exe" set "ISCC=%ProgramFiles%\Inno Setup 6\ISCC.exe"
if exist "%LocalAppData%\Programs\Inno Setup 6\ISCC.exe" set "ISCC=%LocalAppData%\Programs\Inno Setup 6\ISCC.exe"

if "%ISCC%"=="" (
    echo.
    echo Inno Setup was not found - the setup.exe was NOT created.
    echo The program is ready in target\release\BandwidthGuard.exe
    echo Install Inno Setup 6 from https://jrsoftware.org/isdl.php and run build.bat again.
    goto :end
)

"%ISCC%" "/DMyAppVersion=%VERSION%" installer\BandwidthGuard.iss || goto :error

echo.
echo ===========================================================================
echo  Done!  Setup: installer\Output\BandwidthGuard-Setup-%VERSION%.exe
echo ===========================================================================
goto :end

:error
echo.
echo BUILD FAILED - see the messages above.
exit /b 1

:end
endlocal
