#!/usr/bin/env bash
# No installation, privilege changes or network access.
set -euo pipefail
cd "$(dirname "$0")/.."
v=$(sed -n 's/^version = "\([0-9.]*\)"/\1/p' Cargo.toml)
deb="releases/matterflow_${v}_amd64.deb"
rpm="releases/matterflow-$v-1.x86_64.rpm"
(
    cd releases
    diff -u <(sha256sum "${deb##*/}" "${rpm##*/}" | sort) <(sort SHA256SUMS)
    sha256sum --strict --check SHA256SUMS
)
[[ $(dpkg-deb -f "$deb" Version) == "$v" ]]
[[ $(rpm -qp --qf '%{VERSION}-%{RELEASE}.%{ARCH}' "$rpm") == "$v-1.x86_64" ]]
[[ -z $(rpm -qp --scripts "$rpm") ]]
requires=$(rpm -qp --requires "$rpm")
for driver in mesa-libGL mesa-libEGL mesa-dri-drivers; do
    grep -Fx "$driver(x86-64) >= 20.3.5" <<<"$requires"
done
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
dpkg-deb -x "$deb" "$d/deb"
mkdir "$d/rpm"
rpm2cpio "$rpm" | (cd "$d/rpm" && cpio -id --quiet --no-absolute-filenames)
for root in "$d/deb" "$d/rpm"; do
    desktop-file-validate "$root/usr/share/applications/matterflow.desktop"
    test -s "$root/usr/share/doc/matterflow/THIRD_PARTY_NOTICES.txt"
    bin="$root/usr/bin/matterflow"
    test -x "$bin"
    [[ $("$bin" --version) == "MatterFlow Linux $v" ]]
    if readelf -d "$bin" | grep -E 'RPATH|RUNPATH'; then exit 1; fi
    if find "$root" -perm /6000 -type f | grep .; then exit 1; fi
done
