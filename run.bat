@echo off
rem ---------------------------------------------------------------------------
rem  CCleaner Mock - build & run helper
rem
rem  GPUI on Windows needs a linker. This project is pinned to the GNU toolchain
rem  (see rust-toolchain.toml) which uses MinGW-w64's gcc/ld/dlltool. If MinGW is
rem  not on PATH, this script looks for a WinLibs installation done with winget:
rem
rem      winget install --id BrechtSanders.WinLibs.POSIX.UCRT
rem
rem  Any arguments are forwarded to cargo (default: run).
rem ---------------------------------------------------------------------------
setlocal EnableDelayedExpansion

set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"

where gcc.exe >nul 2>nul
if %errorlevel%==0 goto :run

set "FOUND="
for /d %%D in ("%LOCALAPPDATA%\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.*") do (
    if exist "%%~D\mingw64\bin\gcc.exe" set "FOUND=%%~D\mingw64\bin"
)
if not defined FOUND if exist "C:\msys64\mingw64\bin\gcc.exe" set "FOUND=C:\msys64\mingw64\bin"
if not defined FOUND if exist "C:\mingw64\bin\gcc.exe" set "FOUND=C:\mingw64\bin"

if not defined FOUND (
    echo [error] No se encontro MinGW-w64 ^(gcc.exe^).
    echo         Instalalo con:  winget install --id BrechtSanders.WinLibs.POSIX.UCRT
    exit /b 1
)

set "PATH=%FOUND%;%PATH%"

:run
if "%~1"=="" (
    cargo run
) else (
    cargo %*
)
