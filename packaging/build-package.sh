#!/usr/bin/env bash

set -euo pipefail

cd "$(dirname "$0")/.."

APP_ID=$(cat packaging/app-id)
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

BUILD_DIR=$(mktemp -d)
trap 'rm -rf -- "$BUILD_DIR"' EXIT

PROJECT="$PWD"

cargo build --release --locked -j 2

cat > "$BUILD_DIR/PKGBUILD" <<EOF
pkgname=inknote
pkgver=$VERSION
pkgrel=1
pkgdesc='Lightweight handwritten Markdown notebook'
arch=('x86_64')
url='https://github.com/karlmh404/inknote'
depends=('gtk4' 'gtksourceview5' 'cairo' 'pango' 'glib2' 'hicolor-icon-theme')
options=('!strip' '!debug')

license=('MIT')

package() {
    install -Dm644 '$PROJECT/LICENSE' "\$pkgdir/usr/share/licenses/inknote/LICENSE"

    install -Dm755 '$PROJECT/target/release/inknote' "\$pkgdir/usr/bin/inknote"

    install -Dm644 '$PROJECT/packaging/$APP_ID.desktop' \
        "\$pkgdir/usr/share/applications/$APP_ID.desktop"

    install -Dm644 '$PROJECT/assets/inknote.png' \
        "\$pkgdir/usr/share/icons/hicolor/512x512/apps/$APP_ID.png"
}
EOF

mkdir -p "$PROJECT/dist"

(
    cd "$BUILD_DIR"
    PKGDEST="$PROJECT/dist" makepkg --force
)

echo
echo "Package created successfully."
ls -lh "$PROJECT/dist/"
