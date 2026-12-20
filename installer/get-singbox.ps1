# Собирает закреплённый sing-box и кладёт его вместе с лицензией в binaries.
param(
  [ValidateSet("amd64", "arm64")] [string]$Arch = "amd64"
)
$ErrorActionPreference = "Stop"
$pin = Get-Content (Join-Path $PSScriptRoot "sing-box.env") -Raw | ConvertFrom-StringData
$version = $pin.SING_BOX_VERSION.TrimStart("v")
$module = "github.com/sagernet/sing-box"
$bin = Join-Path (Split-Path -Parent $PSScriptRoot) "src-tauri\binaries"
$exe = Join-Path $bin "sing-box.exe"
$license = Join-Path $bin "LICENSE-sing-box.txt"
$stamp = Join-Path $bin "sing-box.exe.build"
$ldflags = "-s -w -X $module/constant.Version=$version"
$recipe = "$version windows/$Arch $($pin.SING_BOX_TAGS) $ldflags"

# У бинарника той же версии могут быть другие теги или отладочные символы.
# Хеш также обнаруживает подмену файла через параметр -SingBox.
if ((Test-Path -LiteralPath $exe) -and (Test-Path -LiteralPath $license) -and (Test-Path -LiteralPath $stamp)) {
  $cached = [string](Get-Content -LiteralPath $stamp -Raw)
  if ($cached.TrimEnd() -eq "$recipe $((Get-FileHash -LiteralPath $exe).Hash)") { return }
}

$source = & go mod download -json "$module@$($pin.SING_BOX_VERSION)" | ConvertFrom-Json
if ($LASTEXITCODE -ne 0 -or -not $source.Dir) { throw "Не удалось получить исходники $module@$version" }

New-Item -ItemType Directory -Force -Path $bin | Out-Null
$staged = Join-Path $bin "sing-box-$([guid]::NewGuid()).exe"
$savedGOOS = $env:GOOS
$savedGOARCH = $env:GOARCH
$savedCGO = $env:CGO_ENABLED
Push-Location -LiteralPath $source.Dir
try {
  $env:GOOS = "windows"
  $env:GOARCH = $Arch
  $env:CGO_ENABLED = "0"
  & go build -mod=readonly -trimpath -tags $pin.SING_BOX_TAGS -ldflags $ldflags -o $staged ./cmd/sing-box
  if ($LASTEXITCODE -ne 0) { throw "Сборка sing-box завершилась с кодом $LASTEXITCODE" }
  Copy-Item (Join-Path $source.Dir "LICENSE") $license -Force
  $hash = (Get-FileHash -LiteralPath $staged).Hash
  Move-Item -LiteralPath $staged -Destination $exe -Force
  Set-Content -LiteralPath $stamp -Value "$recipe $hash"
} finally {
  Pop-Location
  $env:GOOS = $savedGOOS
  $env:GOARCH = $savedGOARCH
  $env:CGO_ENABLED = $savedCGO
  if (Test-Path -LiteralPath $staged) { Remove-Item -LiteralPath $staged }
}
