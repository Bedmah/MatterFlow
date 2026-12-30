#!/usr/bin/env bash
# Produce the public manifest from the exact DEB/RPM pair verified for publication.
set -euo pipefail
cd "$(dirname "$0")/.."
v=$(sed -n 's/^version = "\([0-9.]*\)"/\1/p' Cargo.toml)
[[ $v =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
deb="matterflow_${v}_amd64.deb"
rpm="matterflow-$v-1.x86_64.rpm"
(
    cd releases
    diff -u <(sha256sum "$deb" "$rpm" | sort) <(sort SHA256SUMS)
)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
[[ $(dpkg-deb -f "releases/$deb" Version) == "$v" ]]
dpkg-deb --fsys-tarfile "releases/$deb" | tar -xOf - ./usr/share/doc/matterflow/THIRD_PARTY_NOTICES.txt > "$work/notices"
python3 packaging/sbom.py "$work/notices" > "$work/SBOM.json"
mv "$work/SBOM.json" releases/SBOM.json
cd releases
sha256sum "$deb" "$rpm" SBOM.json > "$work/SHA256SUMS.txt"
sha256sum --strict -c "$work/SHA256SUMS.txt"
mv "$work/SHA256SUMS.txt" .
