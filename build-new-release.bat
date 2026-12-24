@echo off
rem INFX HW Monitor release builder.
rem   build-new-release.bat              release build, installer, W drive copy, GitHub Release
rem   build-new-release.bat --no-github  same, but skips the GitHub Release
rem The version comes from the commit count, so every change must be committed and pushed first.
setlocal EnableExtensions EnableDelayedExpansion
cd /d "%~dp0"

set "TOTAL_STEPS=6"
set "APP_EXE=%~dp0target\release\infx_hw_monitor.exe"
set "ISS_FILE=%~dp0installer\infx_hw_monitor.iss"
set "OUTPUT_DIR=%~dp0installer\output"
set "W_RELEASE_DIR=W:\inhouse\infx_hw_monitor"
set "ENABLE_GITHUB_RELEASE=1"
set "VERSION="
set "COMMITS="
set "SETUP_EXE="

:parse_args
if "%~1"=="" goto parse_args_done
if /i "%~1"=="--no-github" set "ENABLE_GITHUB_RELEASE=0"
shift
goto parse_args
:parse_args_done

echo ============================================================
echo  INFX HW Monitor release builder
echo ============================================================

call :Step 1 "Check git state"
for /f "delims=" %%S in ('git status --porcelain') do (
  call :Error "Uncommitted changes found. Commit and push first."
  goto fail
)
for /f "delims=" %%B in ('git rev-parse --abbrev-ref HEAD') do set "BRANCH=%%B"
if not "%BRANCH%"=="main" (
  call :Error "Current branch is %BRANCH%. Releases are built from main only."
  goto fail
)
git fetch --quiet origin main
if errorlevel 1 goto fail
for /f "delims=" %%H in ('git rev-parse HEAD') do set "LOCAL_HEAD=%%H"
for /f "delims=" %%H in ('git rev-parse origin/main') do set "REMOTE_HEAD=%%H"
if not "%LOCAL_HEAD%"=="%REMOTE_HEAD%" (
  call :Error "HEAD differs from origin/main. Push or pull first."
  goto fail
)
for /f "delims=" %%C in ('git rev-list --count HEAD') do set "COMMITS=%%C"
if not defined COMMITS goto fail
echo [INFO] Commit: %LOCAL_HEAD%

call :Step 2 "Build release"
cargo build --release
if errorlevel 1 goto fail
if not exist "%APP_EXE%" (
  call :Error "Missing exe: %APP_EXE%"
  goto fail
)
for /f "delims=" %%V in ('"%APP_EXE%" --version') do set "VERSION=%%V"
if not defined VERSION (
  call :Error "Could not read the version from the exe."
  goto fail
)
set "SETUP_EXE=%OUTPUT_DIR%\install_infx_hw_monitor_%VERSION%.exe"
echo [INFO] Version: %VERSION%
echo [INFO] Installer: %SETUP_EXE%

call :Step 3 "Build installer"
set "ISCC="
for /f "delims=" %%I in ('where iscc 2^>nul') do if not defined ISCC set "ISCC=%%I"
if not defined ISCC if exist "%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe" set "ISCC=%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe"
if not defined ISCC if exist "%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe" set "ISCC=%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe"
if not defined ISCC (
  call :Error "Inno Setup 6 (ISCC.exe) was not found."
  goto fail
)
"%ISCC%" /Q "/DAppVersion=%VERSION%" "/DAppVersionNumeric=0.%COMMITS%.0.0" "%ISS_FILE%"
if errorlevel 1 goto fail
if not exist "%SETUP_EXE%" (
  call :Error "Missing installer: %SETUP_EXE%"
  goto fail
)
powershell.exe -NoProfile -Command "Get-FileHash -Algorithm SHA256 '%SETUP_EXE%' | Format-List"

call :Step 4 "Copy installer to W drive"
echo [INFO] Target directory: %W_RELEASE_DIR%
if not exist "%W_RELEASE_DIR%" (
  call :Error "Missing W release directory: %W_RELEASE_DIR%"
  goto fail
)
copy /Y "%SETUP_EXE%" "%W_RELEASE_DIR%\"
if errorlevel 1 goto fail

call :Step 5 "GitHub release"
if "%ENABLE_GITHUB_RELEASE%"=="1" (
  echo [INFO] GitHub tag: %VERSION%
  gh release create "%VERSION%" "%SETUP_EXE%" --title "%VERSION%" --notes "INFX HW Monitor %VERSION%" --latest --target main
  if errorlevel 1 goto fail
  gh release view "%VERSION%" --json tagName,url,assets --jq "{tagName,url,assets:[.assets[].name]}"
) else (
  echo [INFO] Skipping GitHub release ^(--no-github^).
)

call :Step 6 "Done"
echo Release build completed successfully.
echo Version: %VERSION%
echo W target: %W_RELEASE_DIR%\install_infx_hw_monitor_%VERSION%.exe
exit /b 0

:fail
set "FAIL_CODE=%ERRORLEVEL%"
if "%FAIL_CODE%"=="0" set "FAIL_CODE=1"
echo Release build failed. Exit code: %FAIL_CODE%
exit /b %FAIL_CODE%

:Step
echo.
echo [STEP %~1/%TOTAL_STEPS%] %~2
exit /b 0

:Error
echo [ERROR] %~1
exit /b 0
