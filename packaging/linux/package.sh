#!/bin/sh
# Turns a built Linux program into the files a release needs: a .tar.gz and a .deb in dist/.
#   packaging/linux/package.sh x86_64 rust/target/release/vitals
set -eu
arch=$1
program=$2
cd "$(dirname "$0")/../.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' rust/Cargo.toml | head -1)
case $arch in x86_64) deb_arch=amd64 ;; aarch64) deb_arch=arm64 ;; *) echo "unknown $arch" >&2; exit 1 ;; esac
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p dist

mkdir "$work/tar"
install -m 755 "$program" "$work/tar/vitals-hwbar"
install -m 644 assets/vitals.png "$work/tar/vitals-hwbar.png"
install -m 644 LICENSE "$work/tar/LICENSE"
tar -czf "dist/vitals-hwbar-linux-$arch.tar.gz" --owner=0 --group=0 -C "$work/tar" vitals-hwbar vitals-hwbar.png LICENSE

root=$work/deb
install -Dm 755 "$program" "$root/usr/bin/vitals-hwbar"
install -Dm 644 assets/vitals.png "$root/usr/share/icons/hicolor/256x256/apps/vitals-hwbar.png"
install -Dm 644 packaging/linux/vitals-hwbar.desktop "$root/usr/share/applications/vitals-hwbar.desktop"
install -Dm 644 LICENSE "$root/usr/share/doc/vitals-hwbar/copyright"
mkdir "$root/DEBIAN"
cat > "$root/DEBIAN/control" <<CONTROL
Package: vitals-hwbar
Version: $version
Architecture: $deb_arch
Maintainer: KumarRoushan9234 <KumarRoushan9234@users.noreply.github.com>
Depends: libc6 (>= 2.35), fontconfig
Section: utils
Priority: optional
Homepage: https://github.com/KumarRoushan9234/Vitals
Description: Tiny always-on-top hardware widget
 Shows CPU, GPU, RAM, network, disk and battery in a small box that stays
 above other windows.
CONTROL
dpkg-deb --root-owner-group --build "$root" "dist/vitals-hwbar_${version}_$deb_arch.deb" >/dev/null
ls -l dist/vitals-hwbar*
