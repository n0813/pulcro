<#
.SYNOPSIS
    Compila y ejecuta CCleaner Mock (GPUI + Rust).

.DESCRIPTION
    GPUI en Windows necesita un enlazador. El proyecto usa el toolchain GNU
    (ver rust-toolchain.toml), que utiliza gcc/ld/dlltool de MinGW-w64.
    Si MinGW no esta en el PATH, este script busca una instalacion de WinLibs
    hecha con winget:

        winget install --id BrechtSanders.WinLibs.POSIX.UCRT

    Los argumentos se pasan a cargo (por defecto: run).

.EXAMPLE
    .\run.ps1
    .\run.ps1 build --release
#>
$ErrorActionPreference = "Stop"

$cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
if ($env:Path -notlike "*$cargoBin*") { $env:Path = "$cargoBin;$env:Path" }

function Test-HasGcc {
    return [bool](Get-Command gcc.exe -ErrorAction SilentlyContinue)
}

if (-not (Test-HasGcc)) {
    $candidates = @()
    $packages = Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Packages"
    if (Test-Path $packages) {
        $candidates += Get-ChildItem $packages -Directory -Filter "BrechtSanders.WinLibs.*" -ErrorAction SilentlyContinue |
            ForEach-Object { Join-Path $_.FullName "mingw64\bin" }
    }
    $candidates += "C:\msys64\mingw64\bin", "C:\mingw64\bin"

    $mingw = $candidates | Where-Object { Test-Path (Join-Path $_ "gcc.exe") } | Select-Object -First 1
    if (-not $mingw) {
        Write-Host "[error] No se encontro MinGW-w64 (gcc.exe)." -ForegroundColor Red
        Write-Host "        Instalalo con: winget install --id BrechtSanders.WinLibs.POSIX.UCRT" -ForegroundColor Yellow
        exit 1
    }
    $env:Path = "$mingw;$env:Path"
}

# Note: wrap in @(...) so $cargoArgs is always an array; splatting a plain
# string variable with @ in Windows PowerShell would pass its characters.
$cargoArgs = @(if ($args.Count -gt 0) { $args } else { "run" })
& cargo @cargoArgs
exit $LASTEXITCODE
