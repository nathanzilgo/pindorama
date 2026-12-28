# Compila e monta dist\Pindorama.vst3 e dist\Pindorama.exe.
#   -Instalar      copia o VST3 para a pasta de plugins do sistema (PowerShell como administrador)
#   -InstalarApp   instala o app só para você, com atalhos no menu Iniciar e na área de trabalho
param([switch]$Instalar, [switch]$InstalarApp)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

cargo build --release --lib
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$bin = 'dist\Pindorama.vst3\Contents\x86_64-win'
New-Item -ItemType Directory -Force $bin | Out-Null
Copy-Item target\release\pindorama.dll "$bin\Pindorama.vst3" -Force

# O ASIO entra só no app, e só se as ferramentas estiverem em ferramentas\ (veja o README).
$features = @()
$tools = "$PSScriptRoot\ferramentas".Replace('\', '/')
if (Test-Path $tools) {
    $env:LIBCLANG_PATH = "$tools/llvm/bin"
    $env:CPAL_ASIO_DIR = "$tools/ASIOSDK"
    $env:CXXFLAGS = $env:BINDGEN_EXTRA_CLANG_ARGS = "-I$tools/ASIOSDK"
    $features = '--features', 'asio'
}
cargo build --release --bin pindorama-app @features
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Copy-Item target\release\pindorama-app.exe dist\Pindorama.exe -Force
Write-Host "Pronto: $PSScriptRoot\dist\Pindorama.vst3"

if ($Instalar) {
    Copy-Item dist\Pindorama.vst3 "$env:CommonProgramFiles\VST3" -Recurse -Force
    Write-Host "Instalado em $env:CommonProgramFiles\VST3"
}

if ($InstalarApp) {
    $app = "$env:LOCALAPPDATA\Programs\Pindorama"
    New-Item -ItemType Directory -Force $app | Out-Null
    Copy-Item dist\Pindorama.exe, pindorama.ico $app -Force
    $shell = New-Object -ComObject WScript.Shell
    foreach ($place in 'Desktop', 'Programs') {
        $link = $shell.CreateShortcut("$([Environment]::GetFolderPath($place))\Pindorama.lnk")
        $link.TargetPath = "$app\Pindorama.exe"
        $link.WorkingDirectory = $app
        $link.IconLocation = "$app\pindorama.ico"
        $link.Save()
    }
    Write-Host "App instalado em $app"
}
