#!/usr/bin/env bash
# Собирает закреплённый sing-box и кладёт его вместе с лицензией в binaries.
set -euo pipefail
INSTALLER="$(cd "$(dirname "$0")" && pwd)"
source "$INSTALLER/sing-box.env"
VERSION="${SING_BOX_VERSION#v}"
MODULE=github.com/sagernet/sing-box
BIN="$INSTALLER/../src-tauri/binaries"
SB="$BIN/sing-box"
LICENSE="$BIN/LICENSE-sing-box.txt"
STAMP="$BIN/sing-box.build"
LDFLAGS="-s -w -X $MODULE/constant.Version=$VERSION"
RECIPE="$VERSION $(go env GOOS GOARCH | paste -sd /) $SING_BOX_TAGS $LDFLAGS"

# Одной версии недостаточно: опции сборки и сам бинарник могли измениться.
if [[ -x "$SB" && -f "$LICENSE" && -f "$STAMP" ]] &&
   [[ $(cat "$STAMP") == "$RECIPE $(sha256sum < "$SB")" ]]; then
  exit 0
fi

go mod download "$MODULE@$SING_BOX_VERSION"
SOURCE="$(go env GOMODCACHE)/$MODULE@$SING_BOX_VERSION"
mkdir -p "$BIN"
TMP=$(mktemp -d)
trap 'rm -rf -- "$TMP"' EXIT
(
  cd "$SOURCE"
  CGO_ENABLED=0 go build -mod=readonly -trimpath -tags "$SING_BOX_TAGS" \
    -ldflags "$LDFLAGS" -o "$TMP/sing-box" ./cmd/sing-box
)
install -m 644 "$SOURCE/LICENSE" "$LICENSE"
install -m 755 "$TMP/sing-box" "$SB"
printf '%s %s\n' "$RECIPE" "$(sha256sum < "$TMP/sing-box")" > "$STAMP"
