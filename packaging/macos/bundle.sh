#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../.."
test "$(uname -m)" = arm64
profile="${1:-release}"
[[ "$profile" == release || "$profile" == debug ]] || { echo "Use release or debug" >&2; exit 1; }
output="${DESKFACET_DIST_DIR:-dist}"
if [[ "$profile" == release && -n "${DESKFACET_SIGN_IDENTITY:-}" ]]; then
  : "${DESKFACET_NOTARY_PROFILE:?Signed releases require a notarytool profile; see docs/MACOS_SIGNING.md}"
fi
version="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' packaging/macos/Info.plist)"
export MACOSX_DEPLOYMENT_TARGET=15.0
if [[ "$profile" == release ]]; then cargo build --locked --release --target aarch64-apple-darwin; else cargo build --locked --target aarch64-apple-darwin; fi
bundle="$output/DeskFacet.app"
mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources" "$output/AppIcon.iconset"
# Rebuild the executable directory so incremental builds drop obsolete aliases
# and preserve the exact filename on case-insensitive volumes.
find "$bundle/Contents/MacOS" -maxdepth 1 \( -type l -o -name deskfacet \) -delete
cp "target/aarch64-apple-darwin/$profile/DeskFacet" "$bundle/Contents/MacOS/DeskFacet"
cp packaging/macos/Info.plist "$bundle/Contents/Info.plist"
cp -R packaging/macos/zh-Hans.lproj "$bundle/Contents/Resources/"
for dimension in 16 32 128 256 512; do
  sips -z "$dimension" "$dimension" assets/icons/app.png --out "$output/AppIcon.iconset/icon_${dimension}x${dimension}.png" >/dev/null
  double=$((dimension*2))
  sips -z "$double" "$double" assets/icons/app.png --out "$output/AppIcon.iconset/icon_${dimension}x${dimension}@2x.png" >/dev/null
done
iconutil -c icns "$output/AppIcon.iconset" -o "$bundle/Contents/Resources/AppIcon.icns"
cp LICENSE README.md "$bundle/Contents/Resources/"
if [[ -f dist/THIRD_PARTY_NOTICES.txt ]]; then cp dist/THIRD_PARTY_NOTICES.txt "$bundle/Contents/Resources/"; fi
if [[ "$profile" == release && -n "${DESKFACET_SIGN_IDENTITY:-}" ]]; then
  bash packaging/macos/distribute.sh "$bundle" "$version" "$output"
  exit 0
elif [[ -n "${DESKFACET_SIGN_IDENTITY:-}" ]]; then
  codesign --force --options runtime --timestamp --sign "$DESKFACET_SIGN_IDENTITY" "$bundle"
else
  echo "LOCAL TEST: ad-hoc signatures change with the executable; macOS may require adding this app again in Screen Recording settings."
  codesign --force --deep --sign - "$bundle"
fi
codesign --verify --deep --strict "$bundle"
if [[ "$profile" == release ]]; then
  ditto -c -k --keepParent "$bundle" "$output/DeskFacet_${version}_macos-arm64_unsigned.zip"
  hdiutil create -volname "DeskFacet (unsigned)" -srcfolder "$bundle" -ov -format UDZO "$output/DeskFacet_${version}_macos-arm64_unsigned.dmg"
fi
