@echo off
setlocal
cd /d "%~dp0"
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
if exist "%VSWHERE%" (
  for /f "usebackq tokens=*" %%i in (`"%VSWHERE%" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "VS_PATH=%%i"
)
if defined VS_PATH (
  call "%VS_PATH%\VC\Auxiliary\Build\vcvars64.bat" >nul 2>nul
  if errorlevel 1 exit /b %errorlevel%
) else (
  echo warning: vswhere not found, skipping vcvars load >&2
)
cargo %*
exit /b %errorlevel%
