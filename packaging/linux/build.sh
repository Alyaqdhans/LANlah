#!/usr/bin/env bash
# Packs the application for Linux: an AppImage, a package for Debian and one for
# Fedora and their relatives, and an archive.
#
#   packaging/linux/build.sh <version> <output folder> <program>
#
# The tools for the AppImage are downloaded once and checked. Everything the
# application needs is part of every desktop, so nothing else is packed with it.
set -euo pipefail

version=$1 output=$2 program=$3
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p "$output"
output=$(cd "$output" && pwd)

machine=$(uname -m)
case $machine in
  x86_64)
    debian=amd64
    tool_sum=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
    runtime_sum=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
  aarch64)
    debian=arm64
    tool_sum=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158
    runtime_sum=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
  *) echo "no packages for $machine" >&2; exit 1 ;;
esac
name="LANlah-$version-linux-$machine"
date=$(date -u -d "@${SOURCE_DATE_EPOCH:-$(date +%s)}" +%F)

# What ends up below /usr in every package.
usr="$stage/usr"
install -Dm755 "$program" "$usr/bin/lanlah"
install -Dm644 "$here/lanlah.desktop" "$usr/share/applications/lanlah.desktop"
install -Dm644 "$root/assets/icon/lanlah.svg" "$usr/share/icons/hicolor/scalable/apps/lanlah.svg"
for size in 256 512; do
  install -Dm644 "$root/assets/icon/lanlah-$size.png" \
    "$usr/share/icons/hicolor/${size}x$size/apps/lanlah.png"
done
kinds=io.github.alyaqdhans.LANlah.xml
install -Dm644 "$here/io.github.alyaqdhans.LANlah.mime.xml" "$usr/share/mime/packages/$kinds"
info=io.github.alyaqdhans.LANlah.metainfo.xml
mkdir -p "$usr/share/metainfo"
sed "s/@VERSION@/$version/; s/@DATE@/$date/" "$here/$info" > "$usr/share/metainfo/$info"
licenses="$usr/share/doc/lanlah/THIRD-PARTY-LICENSES.txt"
python3 "$root/packaging/licenses.py" "$licenses" "$machine-unknown-linux-gnu"

# --- The archive, for everybody who installs things on their own ---
archive="$stage/$name"
mkdir "$archive"
cp -r "$usr/bin" "$usr/share" "$archive/"
cp "$root/LICENSE" "$archive/"
tar --owner=0 --group=0 --sort=name -C "$stage" -czf "$output/$name.tar.gz" "$name"

# --- The Debian package ---
package="$stage/debian"
mkdir -p "$package/DEBIAN" "$package/usr"
cp -r "$usr/." "$package/usr/"
cp "$here/copyright" "$package/usr/share/doc/lanlah/copyright"
cat > "$package/DEBIAN/control" <<CONTROL
Package: lanlah
Version: $version
Section: net
Priority: optional
Architecture: $debian
Installed-Size: $(du -sk "$package/usr" | cut -f1)
Depends: libc6 (>= 2.35), libasound2 | libasound2t64, libxkbcommon0, libxkbcommon-x11-0, libx11-xcb1, libxcursor1, libxi6
Recommends: libvulkan1, mesa-vulkan-drivers, xdg-desktop-portal
Maintainer: Alyaqdhans <Alyaqdhans@users.noreply.github.com>
Homepage: https://github.com/Alyaqdhans/LANlah
Description: Voice calls, screen sharing, files and chat on your own network
 LANlah connects the people on your network directly, with no server and no
 account. It also works over virtual networks such as Radmin VPN, Tailscale,
 NetBird and ZeroTier.
CONTROL
dpkg-deb --root-owner-group -Zxz --build "$package" "$output/lanlah_${version}_$debian.deb" > /dev/null

# --- The RPM package ---
# rpmbuild finds out by itself what the program is linked to. Whatever it only
# opens while it runs has to be named, by the names of the libraries, because
# every distribution calls its packages differently.
top="$stage/rpm"
mkdir -p "$top/SPECS"
cat > "$top/SPECS/lanlah.spec" <<SPEC
%global debug_package %{nil}
%global __os_install_post %{nil}
%global _build_id_links none
%global _binary_payload w19.zstdio
%global _buildhost lanlah
%global use_source_date_epoch_as_buildtime 1
%global clamp_mtime_to_source_date_epoch 1

Name: lanlah
Version: $version
Release: 1
Summary: Voice calls, screen sharing, files and chat on your own network
License: GPL-3.0-or-later
URL: https://github.com/Alyaqdhans/LANlah
Requires: libxkbcommon.so.0()(64bit)
Requires: libxkbcommon-x11.so.0()(64bit)
Requires: libX11-xcb.so.1()(64bit)
Requires: libXcursor.so.1()(64bit)
Requires: libXi.so.6()(64bit)
Recommends: libvulkan.so.1()(64bit)
Recommends: xdg-desktop-portal

%description
LANlah connects the people on your network directly, with no server and no
account. It also works over virtual networks such as Radmin VPN, Tailscale,
NetBird and ZeroTier.

%install
mkdir -p %{buildroot}
cp -r "$usr" %{buildroot}/usr
install -Dm644 "$root/LICENSE" %{buildroot}/usr/share/licenses/lanlah/LICENSE

%files
%defattr(-,root,root)
/usr/bin/lanlah
/usr/share/applications/lanlah.desktop
/usr/share/icons/hicolor/*/apps/lanlah.*
/usr/share/metainfo/$info
/usr/share/mime/packages/$kinds
%dir /usr/share/doc/lanlah
%doc /usr/share/doc/lanlah/THIRD-PARTY-LICENSES.txt
%dir /usr/share/licenses/lanlah
%license /usr/share/licenses/lanlah/LICENSE
SPEC
rpmbuild --quiet -bb --target "$machine" --define "_topdir $top" "$top/SPECS/lanlah.spec"
cp "$top/RPMS/$machine/"*.rpm "$output/"
rpm --query --requires --package "$output"/*.rpm

# --- The AppImage ---
tools="${XDG_CACHE_HOME:-$HOME/.cache}/lanlah-packaging"
mkdir -p "$tools"
fetch() {
  local file="$tools/$1"
  [ -f "$file" ] || curl -fsSL --retry 3 -o "$file" "$2"
  echo "$3  $file" | sha256sum --check --quiet
}
github=https://github.com/AppImage
fetch "appimagetool-1.9.1-$machine" \
  "$github/appimagetool/releases/download/1.9.1/appimagetool-$machine.AppImage" "$tool_sum"
fetch "runtime-20251108-$machine" \
  "$github/type2-runtime/releases/download/20251108/runtime-$machine" "$runtime_sum"
chmod +x "$tools/appimagetool-1.9.1-$machine"

image="$stage/AppDir"
mkdir "$image"
cp -r "$usr" "$image/usr"
ln -s usr/bin/lanlah "$image/AppRun"
ln -s usr/share/applications/lanlah.desktop "$image/lanlah.desktop"
cp "$root/assets/icon/lanlah-256.png" "$image/lanlah.png"
ln -s lanlah.png "$image/.DirIcon"
ARCH=$machine VERSION=$version "$tools/appimagetool-1.9.1-$machine" --appimage-extract-and-run \
  --no-appstream --runtime-file "$tools/runtime-20251108-$machine" \
  "$image" "$output/$name.AppImage"
chmod +x "$output/$name.AppImage"
ls -l "$output"
