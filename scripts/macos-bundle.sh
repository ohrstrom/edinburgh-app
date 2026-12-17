#!/usr/bin/env bash
# EDInburgh.app for Apple silicon and Intel, in a disk image: target/dist/EDInburgh-VERSION-macos.dmg
#
#   SIGN_IDENTITY     "Developer ID Application: …" or its hash. Without: only for this computer
#   NOTARY_PROFILE    notarize with credentials in the keychain (xcrun notarytool store-credentials), or
#   NOTARY_KEY, NOTARY_KEY_ID, NOTARY_ISSUER    with an API key (path of the .p8 file)
set -euo pipefail
cd "$(dirname "$0")/.."

export MACOSX_DEPLOYMENT_TARGET=11.0
identity="${SIGN_IDENTITY:--}"
version="$(cargo pkgid | sed 's/.*[#@]//')"
dist=target/dist
app="$dist/image/EDInburgh.app"
dmg="$dist/EDInburgh-$version-macos.dmg"

programs=()
for target in aarch64-apple-darwin x86_64-apple-darwin; do
  cargo build --release --locked --target "$target"
  programs+=("target/$target/release/edinburgh-app")
done

/bin/rm -rf "$dist"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$dist/icon.iconset"
lipo -create "${programs[@]}" -output "$app/Contents/MacOS/edinburgh-app"
# only numbers are allowed there: without -rc.1
sed -e "s/@VERSION@/${version%%-*}/" -e "s/@MINIMUM@/$MACOSX_DEPLOYMENT_TARGET/" \
  packaging/Info.plist.in > "$app/Contents/Info.plist"
for size in 16 32 128 256 512; do
  sips -z $size $size assets/icon.png --out "$dist/icon.iconset/icon_${size}x$size.png" > /dev/null
  sips -z $((size * 2)) $((size * 2)) assets/icon.png \
    --out "$dist/icon.iconset/icon_${size}x$size@2x.png" > /dev/null
done
iconutil -c icns "$dist/icon.iconset" -o "$app/Contents/Resources/icon.icns"

# notarization needs the hardened runtime and a timestamp. No entitlements: nothing is exempted
options=(--force --sign "$identity")
[ "$identity" = "-" ] || options+=(--timestamp)
codesign "${options[@]}" --options runtime "$app"
codesign --verify --strict --verbose "$app"

ln -s /Applications "$dist/image/Applications"
cp LICENSE "$dist/image/LICENSE.txt"
hdiutil create -quiet -volname EDInburgh -srcfolder "$dist/image" -format UDZO "$dmg"
codesign "${options[@]}" "$dmg"

notary=()
if [ -n "${NOTARY_PROFILE:-}" ]; then
  notary=(--keychain-profile "$NOTARY_PROFILE")
elif [ -n "${NOTARY_KEY:-}" ]; then
  notary=(--key "$NOTARY_KEY" --key-id "$NOTARY_KEY_ID" --issuer "$NOTARY_ISSUER")
fi
if [ ${#notary[@]} -gt 0 ]; then
  # "Invalid" does not fail in all versions, but there is nothing to staple then
  xcrun notarytool submit "$dmg" "${notary[@]}" --wait --timeout 30m
  xcrun stapler staple "$dmg"
  spctl --assess --type open --context context:primary-signature --verbose "$dmg"
else
  echo "Not notarized: no credentials"
fi
echo "$dmg"
