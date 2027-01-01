# Builds Mino for Windows: the app and its installer (NSIS, not signed). Never changes the version.
#   powershell -ExecutionPolicy Bypass -File build.ps1
# Text in this file stays ASCII: Windows PowerShell 5.1 reads a script without a BOM in the system code page.
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot

# Tools installed a moment ago are not on the PATH of a window that was open before.
foreach ($folder in "$env:ProgramFiles\nodejs", "$env:USERPROFILE\.cargo\bin") {
  if ((Test-Path $folder) -and (($env:Path -split ';') -notcontains $folder)) { $env:Path = "$env:Path;$folder" }
}
foreach ($tool in 'node', 'npm.cmd', 'cargo', 'rustc') {
  if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) { throw "Missing $tool. Mino needs Node 22 or later, Rust (MSVC) and the Visual Studio C++ Build Tools." }
}
$nodeMajor = [int](((node --version) -replace '^v', '') -split '\.')[0]
if ($nodeMajor -lt 22) { throw "Node 22 or later is needed; this is $(node --version)." }
$rustHost = (rustc -vV | Where-Object { $_ -like 'host:*' }) -replace '^host:\s*', ''
if ($rustHost -notlike '*-pc-windows-msvc') { throw "Rust must use the MSVC toolchain; this is $rustHost." }

if (-not (Test-Path 'node_modules')) {
  npm.cmd ci --no-audit --no-fund
  if ($LASTEXITCODE -ne 0) { throw 'npm ci failed.' }
}

# Only the previous installers go; Cargo keeps its caches.
$bundle = 'src-tauri\target\release\bundle\nsis'
if (Test-Path -LiteralPath $bundle) {
  Get-ChildItem -LiteralPath $bundle -File -Filter 'Mino_*-setup.exe' | Remove-Item -Force
}

# --locked makes Cargo stop instead of changing Cargo.lock.
npm.cmd run tauri -- build -- --locked
if ($LASTEXITCODE -ne 0) { throw 'The build failed.' }

$installer = Get-ChildItem -LiteralPath $bundle -File -Filter 'Mino_*-setup.exe' -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $installer) { throw "The build finished without an installer in $bundle." }
if (Get-ChildItem dist -Recurse -Filter *.map) { throw 'dist contains source maps, which would ship inside the app.' }
Write-Host "Installer: $($installer.FullName)"
Write-Host "SHA-256:   $((Get-FileHash $installer.FullName -Algorithm SHA256).Hash.ToLower())"
