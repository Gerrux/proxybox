# Установщик Windows содержит нативное окно GPUI. Tauri CLI нужен для
# упаковки NSIS с прежним идентификатором, языками и хуками службы.
#   pwsh installer\build.ps1 [-SingBox путь\к\sing-box.exe] [-Thumbprint ...]
param(
  [string]$Triple = "",
  [string]$SingBox = "",
  # Отпечаток сертификата Authenticode (sha1). Без него сборка выходит
  # неподписанной, и SmartScreen будет ругаться на установщик.
  [string]$Thumbprint = ""
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot

$previousTarget = $env:CARGO_TARGET_DIR
Push-Location -LiteralPath $root
try {
  $env:CARGO_TARGET_DIR = $null
  $hostTriple = ((& rustc -vV | Select-String "^host: ") -split " ")[1]
  if (-not $Triple) { $Triple = $hostTriple }
  if ($Triple -ne $hostTriple) {
    throw "Соберите установщик на машине $Triple. Служба и окно собираются для $hostTriple."
  }

  Write-Host "== сборка окна GPUI"
  Push-Location -LiteralPath (Join-Path $root "src-gpui")
  try {
    & cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw "Ошибка сборки GPUI" }
  } finally { Pop-Location }

  $desktop = Get-Item -LiteralPath "src-gpui\target\release\pg-desktop.exe"
  $version = (Get-Content -LiteralPath "src-tauri\tauri.conf.json" -Raw | ConvertFrom-Json).version
  if ($desktop.VersionInfo.ProductVersion -ne $version) {
    throw "Версии GPUI ($($desktop.VersionInfo.ProductVersion)) и установщика ($version) расходятся"
  }

  Write-Host "== sidecars (release)"
  & (Join-Path $PSScriptRoot "sidecars.ps1") -Config release -Triple $Triple -SingBox $SingBox -Thumbprint $Thumbprint

  # Отдельный каталог исключает попадание старого pg-desktop.exe из Tauri
  # в NSIS и позволяет подписать копию, не меняя локальный бинарник GPUI.
  $env:CARGO_TARGET_DIR = Join-Path $root "src-tauri\target\gpui"
  $release = Join-Path $env:CARGO_TARGET_DIR "release"
  New-Item -ItemType Directory -Force -Path $release | Out-Null
  $staged = Join-Path $release "pg-desktop.exe"
  Copy-Item -LiteralPath $desktop.FullName -Destination $staged -Force

  $windows = @{ webviewInstallMode = @{ type = "skip" } }
  if ($Thumbprint) {
    $windows.certificateThumbprint = $Thumbprint
    $windows.digestAlgorithm = "sha256"
    $windows.timestampUrl = "http://timestamp.digicert.com"
  } else {
    Write-Warning "Сборка без подписи. SmartScreen будет предупреждать при установке (см. -Thumbprint)"
  }
  $config = Join-Path $env:CARGO_TARGET_DIR "gpui.conf.json"
  $json = @{ bundle = @{ windows = $windows } } | ConvertTo-Json -Depth 6
  [IO.File]::WriteAllText($config, $json, [Text.UTF8Encoding]::new($false))

  Write-Host "== упаковка GPUI в NSIS"
  & cargo tauri bundle --bundles nsis --config $config
  if ($LASTEXITCODE -ne 0) { throw "Ошибка упаковки NSIS" }
  $installers = Get-ChildItem -LiteralPath (Join-Path $release "bundle\nsis") -Filter "*.exe"
  if (-not $installers) { throw "Установщик GPUI не найден" }
  $installers | ForEach-Object { Write-Host "Готово: $($_.FullName)" }
} finally {
  $env:CARGO_TARGET_DIR = $previousTarget
  Pop-Location
}
