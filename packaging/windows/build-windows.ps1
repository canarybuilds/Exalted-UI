# Build & bundle a portable Windows x86_64 Exalted-UI package using MSYS2 MinGW64
# Prerequisites:
#   1. MSYS2 installed at C:\msys64 with:
#      pacman -S mingw-w64-x86_64-gcc mingw-w64-x86_64-pkgconf mingw-w64-x86_64-cairo mingw-w64-x86_64-pango
#   2. Rust GNU toolchain:
#      rustup toolchain install stable-x86_64-pc-windows-gnu
param(
    [string]$MsysRoot = "C:\msys64"
)

$ErrorActionPreference = "Stop"
$MingwBin = Join-Path $MsysRoot "mingw64\bin"
$PkgConfig = Join-Path $MsysRoot "mingw64\lib\pkgconfig"

if (-not (Test-Path $MingwBin)) {
    throw "MSYS2 MinGW64 not found at $MingwBin. Install MSYS2 and mingw-w64-x86_64-pango first."
}

$env:PATH = "$MingwBin;$env:PATH"
$env:PKG_CONFIG_PATH = $PkgConfig

Write-Host "Building Exalted-UI for Windows (x86_64-pc-windows-gnu)..." -ForegroundColor Cyan
cargo +stable-x86_64-pc-windows-gnu build --release --target x86_64-pc-windows-gnu

$OutDir = Join-Path $PSScriptRoot "..\..\dist\Exalted-UI-windows-x86_64"
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
Copy-Item "target\x86_64-pc-windows-gnu\release\exalted-ui.exe" $OutDir -Force
Copy-Item "README.md", "LICENSE" $OutDir -Force

# Copy only required MinGW64 Cairo/Pango DLLs
$Ldd = Join-Path $MsysRoot "usr\bin\ldd.exe"
if (Test-Path $Ldd) {
    & $Ldd (Join-Path $OutDir "exalted-ui.exe") | ForEach-Object {
        if ($_ -match "=>\s+(/mingw64/bin/\S+)") {
            $WinDll = Join-Path $MsysRoot ($Matches[1].TrimStart("/") -replace "/", "\")
            if (Test-Path $WinDll) {
                Copy-Item $WinDll $OutDir -Force
            }
        }
    }
}

$ZipPath = Join-Path $PSScriptRoot "..\..\dist\Exalted-UI-windows-x86_64.zip"
Compress-Archive -Path $OutDir -DestinationPath $ZipPath -Force
Write-Host "Done! Portable package ready at: $ZipPath" -ForegroundColor Green

$Iscc = @(
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
    (Get-Command ISCC.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source)
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1

if ($Iscc) {
    $Version = (Select-String -Path (Join-Path $PSScriptRoot "..\..\Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
    $IssPath = Join-Path $PSScriptRoot "exalted-ui.iss"
    & $Iscc "/DAppVersion=$Version" $IssPath
    if ($LASTEXITCODE -ne 0) { throw "Inno Setup build failed with exit code $LASTEXITCODE" }
    Write-Host "Done! Windows installer ready at: dist\Exalted-UI-Setup-x86_64.exe" -ForegroundColor Green
} else {
    Write-Host "Note: Inno Setup 6 (ISCC.exe) not found; skipped .exe installer build." -ForegroundColor Yellow
}
