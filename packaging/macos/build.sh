#!/usr/bin/env bash
# Packs the application for macOS.
#
#   packaging/macos/build.sh <version> <output folder> <program>...
#
# Several programs, one per processor, become a universal one. The result is
# signed without an identity: Apple's processors refuse to run anything unsigned,
# but there is no paid developer account behind this project.
set -euo pipefail

version=$1 output=$2
shift 2
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

app="$stage/LANlah.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$output"
lipo -create "$@" -output "$app/Contents/MacOS/lanlah"
chmod 755 "$app/Contents/MacOS/lanlah"
sed "s/@VERSION@/$version/g" "$here/Info.plist" > "$app/Contents/Info.plist"
cp "$root/assets/icon/lanlah.icns" "$app/Contents/Resources/lanlah.icns"
cp -R "$here/en.lproj" "$here/ar.lproj" "$app/Contents/Resources/"
cp "$root/LICENSE" "$app/Contents/Resources/LICENSE.txt"
python3 "$root/packaging/licenses.py" "$app/Contents/Resources/THIRD-PARTY-LICENSES.txt" \
  aarch64-apple-darwin x86_64-apple-darwin
plutil -lint "$app/Contents/Info.plist" "$app"/Contents/Resources/*.lproj/InfoPlist.strings
codesign --force --sign - "$app"
codesign --verify --strict "$app"

ln -s /Applications "$stage/Applications"
image="$output/LANlah-$version-macos-universal.dmg"
rm -f "$image"
# With APFS, which is the default, the image is now and then too small for a program that is
# as large as this one: "No space left on device".
hdiutil create -fs HFS+ -volname LANlah -srcfolder "$stage" -format ULFO "$image"
echo "$image"
