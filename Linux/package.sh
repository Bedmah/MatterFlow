#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
[[ $(uname -m) == x86_64 ]] || exit 1
version=$(sed -n 's/^version = "\([0-9.]*\)"/\1/p' Cargo.toml)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
if [[ -z ${MF_BINARY:-} ]]; then
    cargo build --locked --release --bin matterflow
    MF_BINARY=${CARGO_TARGET_DIR:-target}/release/matterflow
fi
[[ $("$MF_BINARY" --version) == "MatterFlow Linux $version" ]]
mkdir -p releases
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
p="$work/payload"
install -Dm755 "$MF_BINARY" "$p/usr/bin/matterflow"
install -Dm644 packaging/matterflow.desktop "$p/usr/share/applications/matterflow.desktop"
install -Dm644 packaging/matterflow.png "$p/usr/share/icons/hicolor/256x256/apps/matterflow.png"
doc="$p/usr/share/doc/matterflow"
install -Dm644 ../LICENSE "$doc/LICENSE"
install -m644 README.md "$doc/README.md"
python3 packaging/notices.py >"$doc/THIRD_PARTY_NOTICES.txt"
deb="matterflow_${version}_amd64.deb"
rpm="matterflow-$version-1.x86_64.rpm"
case ${1:-both} in deb|rpm|both) ;; *) echo 'Usage: ./package.sh [deb|rpm|both]' >&2; exit 2;; esac
files=()
if [[ ${1:-both} != rpm ]]; then
    mkdir "$p/DEBIAN"
    cat >"$p/DEBIAN/control" <<CONTROL
Package: matterflow
Version: $version
Architecture: amd64
Section: net
Priority: optional
Maintainer: Bedmah <Bedmah@users.noreply.github.com>
Homepage: https://github.com/Bedmah/MatterFlow
Depends: libc6 (>= 2.39), libgcc-s1, libglib2.0-0t64, libgstreamer1.0-0, libgstreamer-plugins-base1.0-0, gstreamer1.0-plugins-base, gstreamer1.0-plugins-good, libegl1, libgl1, libxkbcommon0, libxkbcommon-x11-0, libx11-6, libxi6, libxcursor1, libxrandr2, libwayland-client0, libwayland-egl1, libpangocairo-1.0-0, ca-certificates, fontconfig, fonts-dejavu-core, xdg-utils, xdg-desktop-portal
Recommends: xdg-desktop-portal-gtk | xdg-desktop-portal-gnome | xdg-desktop-portal-kde, fonts-noto-core, fonts-noto-cjk, fonts-noto-color-emoji, ffmpeg, gnome-keyring, gstreamer1.0-libav, gstreamer1.0-pulseaudio
Description: MatterFlow desktop client for Mattermost
 Native Linux client with notifications and encrypted local drafts.
CONTROL
    dpkg-deb --root-owner-group -Zxz -z3 --build "$p" "releases/$deb"
    files+=("$deb")
fi
if [[ ${1:-both} != deb ]]; then
    max=$(readelf -W --version-info "$MF_BINARY" | grep -oE 'GLIBC_[0-9.]+' | sort -Vu | tail -1)
    if [[ $(printf '%s\n' "$max" GLIBC_2.32 | sort -V | tail -1) != GLIBC_2.32 ]]; then
        echo "Fedora 33 requires an older build environment ($max). See RELEASE.md" >&2
        exit 1
    fi
    rpmbuild -bb --define "__strip $(command -v strip)" --define "__objdump $(command -v objdump)" --define "_topdir $work" --define "mf_version $version" packaging/matterflow.spec
    cp "$work/RPMS/x86_64/$rpm" releases/
    files+=("$rpm")
fi
(
    cd releases
    if [[ -f $deb && -f $rpm ]]; then files=("$deb" "$rpm"); fi
    sha256sum "${files[@]}" >SHA256SUMS.tmp
    sha256sum --strict -c SHA256SUMS.tmp
    mv SHA256SUMS.tmp SHA256SUMS
)
