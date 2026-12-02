@echo off
rem Cargo runner: sign the desktop binary when signing is configured, then
rem launch it with the arguments cargo appended. Arguments are rebuilt with
rem quotes here instead of being handed to PowerShell, because PowerShell's
rem parameter binder treats flags such as `--out` as its own parameters.
setlocal EnableExtensions
set "EXE=%~1"
if not defined EXE exit /b 1

set "SIGNING="
if /I "%MAHAM_SIGN_WINDOWS%"=="1" set "SIGNING=1"
if defined MAHAM_SIGN_PFX set "SIGNING=1"
if defined MAHAM_SIGN_PFX_BASE64 set "SIGNING=1"
if defined MAHAM_SIGN_CERT_THUMBPRINT set "SIGNING=1"
if defined MAHAM_TRUSTED_SIGNING_DLIB set "SIGNING=1"

if defined SIGNING if /I "%~nx1"=="maham.exe" (
  powershell -NoProfile -ExecutionPolicy Bypass -File "%MAHAM_ROOT%\scripts\sign-windows.ps1" "%EXE%"
)

shift
set "APPARGS="
:collect
if "%~1"=="" goto launch
set "APPARGS=%APPARGS% "%~1""
shift
goto collect

:launch
"%EXE%" %APPARGS%
exit /b %ERRORLEVEL%
