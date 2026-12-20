# Упаковывает нативный клиент Windows через MakeNSIS.
#   pwsh installer/build.ps1 [-SingBox путь/к/sing-box.exe] [-Thumbprint ...]
param(
  [string]$Triple = "",
  [string]$SingBox = "",
  [ValidatePattern('^([0-9a-fA-F]{40})?$')] [string]$Thumbprint = ""
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot

function Get-NsisFile($Url, $Hash, $Path) {
  if ((Test-Path -LiteralPath $Path) -and (Get-FileHash -LiteralPath $Path).Hash -eq $Hash) {
    return
  }
  $download = "$Path.$([guid]::NewGuid()).download"
  try {
    Invoke-WebRequest -Uri $Url -OutFile $download
    if ((Get-FileHash -LiteralPath $download).Hash -ne $Hash) {
      throw "Контрольная сумма $Url не совпала"
    }
    Move-Item -LiteralPath $download -Destination $Path -Force
  } finally {
    if (Test-Path -LiteralPath $download) { Remove-Item -LiteralPath $download }
  }
}

$previousTarget = $env:CARGO_TARGET_DIR
Push-Location -LiteralPath $root
try {
  $env:CARGO_TARGET_DIR = $null
  $hostTriple = ((& rustc -vV | Select-String "^host: ") -split " ")[1]
  if (-not $Triple) { $Triple = $hostTriple }
  if ($Triple -ne $hostTriple) {
    throw "Соберите установщик на машине $Triple. Служба и окно собираются для $hostTriple."
  }
  $arch = switch ($Triple) {
    "x86_64-pc-windows-msvc" { "x64" }
    "aarch64-pc-windows-msvc" { "arm64" }
    default { throw "Неподдерживаемая тройка Windows: $Triple" }
  }

  Write-Host "== сборка окна GPUI"
  Push-Location -LiteralPath (Join-Path $root "src-gpui")
  try {
    & cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw "Ошибка сборки GPUI" }
  } finally { Pop-Location }

  $desktop = Get-Item -LiteralPath "src-gpui/target/release/pg-desktop.exe"
  # Общая версия .deb и Windows; build.rs GPUI берёт свою из Cargo.toml.
  $version = (Get-Content -LiteralPath "src-tauri/tauri.conf.json" -Raw | ConvertFrom-Json).version
  if ($desktop.VersionInfo.ProductVersion -ne $version) {
    throw "Версии GPUI ($($desktop.VersionInfo.ProductVersion)) и установщика ($version) расходятся"
  }

  Write-Host "== sidecars (release)"
  & (Join-Path $PSScriptRoot "sidecars.ps1") -Config release -Triple $Triple -SingBox $SingBox -Thumbprint $Thumbprint

  $output = Join-Path $root "target/nsis"
  $cache = Join-Path $output "tools"
  $staging = Join-Path $output ([guid]::NewGuid())
  $payload = Join-Path $staging "payload"
  New-Item -ItemType Directory -Force -Path $cache, $payload | Out-Null
  $name = "proxybox_${version}_${arch}-setup.exe"
  $package = Join-Path $staging $name

  Write-Host "== упаковка GPUI в NSIS"
  $packing = [Diagnostics.Stopwatch]::StartNew()
  $zip = Join-Path $cache "nsis-3.11.zip"
  $plugin = Join-Path $cache "nsis_tauri_utils.dll"
  Get-NsisFile 'https://github.com/tauri-apps/binary-releases/releases/download/nsis-3.11/nsis-3.11.zip' `
    'C7D27F780DDB6CFFB4730138CD1591E841F4B7EDB155856901CDF5F214394FA1' $zip
  Get-NsisFile 'https://github.com/tauri-apps/nsis-tauri-utils/releases/download/nsis_tauri_utils-v0.5.3/nsis_tauri_utils.dll' `
    '5BA143B5DB4A87D32D6E7802E033330AAE56CBCEABE0D1E3BA41948385AD4709' $plugin
  Expand-Archive -LiteralPath $zip -DestinationPath $staging
  Copy-Item -LiteralPath $desktop.FullName -Destination $payload
  foreach ($binary in @("pg-service", "proxybox", "sing-box")) {
    Copy-Item -LiteralPath "src-tauri/binaries/$binary-$Triple.exe" -Destination "$payload/$binary.exe"
  }
  Copy-Item -LiteralPath "src-tauri/binaries/LICENSE-sing-box.txt" -Destination $payload
  Copy-Item -LiteralPath "crates/core-apps/assets/browser-icons/LICENSE-browser-icons.txt" -Destination $payload
  Copy-Item -LiteralPath "src-tauri/icons/128x128.png" -Destination (Join-Path $payload "notification-logo.png")

  $options = @("/V3", "/WX", "/INPUTCHARSET", "UTF8", "/DVERSION=$version",
    "/DPAYLOAD=$payload", "/DOUTPUT=$package", "/DPLUGINS=$cache")
  if ($Thumbprint) {
    & signtool sign /sha1 $Thumbprint /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 "$payload/pg-desktop.exe"
    if ($LASTEXITCODE -ne 0) { throw "signtool не подписал pg-desktop.exe" }
    $options += "/DTHUMBPRINT=$Thumbprint"
  } else {
    Write-Warning "Сборка без подписи. SmartScreen будет предупреждать при установке (см. -Thumbprint)"
  }

  & "$staging/nsis-3.11/Bin/makensis.exe" @options (Join-Path $PSScriptRoot "proxybox.nsi")
  if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $package)) {
    throw "Ошибка упаковки NSIS"
  }
  $installer = Join-Path $output $name
  Move-Item -LiteralPath $package -Destination $installer -Force
  Write-Host ("Готово: {0} ({1:N2} МиБ, упаковка {2:N1} с)" -f $installer,
    ((Get-Item -LiteralPath $installer).Length / 1MB), $packing.Elapsed.TotalSeconds)
} finally {
  $env:CARGO_TARGET_DIR = $previousTarget
  Pop-Location
  if ($staging -and (Test-Path -LiteralPath $staging)) {
    $resolved = (Resolve-Path -LiteralPath $staging).ProviderPath
    if ((Split-Path -Parent $resolved) -eq $output) {
      Remove-Item -LiteralPath $resolved -Recurse -Force
    }
  }
}
