# Compila e monta dist\Pindorama.vst3. Com -Instalar, copia para a pasta de plugins do
# sistema (precisa de um PowerShell aberto como administrador).
param([switch]$Instalar)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

cargo build --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$bin = 'dist\Pindorama.vst3\Contents\x86_64-win'
New-Item -ItemType Directory -Force $bin | Out-Null
Copy-Item target\release\pindorama.dll "$bin\Pindorama.vst3" -Force
Copy-Item target\release\pindorama-app.exe dist\Pindorama.exe -Force
Write-Host "Pronto: $PSScriptRoot\dist\Pindorama.vst3"

if ($Instalar) {
    Copy-Item dist\Pindorama.vst3 "$env:CommonProgramFiles\VST3" -Recurse -Force
    Write-Host "Instalado em $env:CommonProgramFiles\VST3"
}
