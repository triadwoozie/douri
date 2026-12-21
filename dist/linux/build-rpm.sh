#!/usr/bin/env bash
set -euo pipefail
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
cd "$root"

version=${1:-$(sed -n '/^\[workspace\.package\]/,/^\[/{s/^version = "\([^"]*\)"/\1/p;}' Cargo.toml | head -1)}
if [ -z "$version" ]; then
  echo "error: could not determine version (pass version as \$1 or set [workspace.package].version in Cargo.toml)" >&2
  exit 1
fi

rpm_sources=$(mktemp -d)
trap 'rm -rf "$rpm_sources"' EXIT

cp target/release/douri "$rpm_sources/"
cp dist/linux/io.github.triadwoozie.douri.desktop "$rpm_sources/"
cp dist/linux/io.github.triadwoozie.douri.png "$rpm_sources/"
cp dist/linux/douri-mime.xml "$rpm_sources/"
cp dist/README-linux.txt "$rpm_sources/README.txt"

rpm_ver="${version//-/\~}"

rpmbuild -bb dist/linux/douri.spec \
  --define "_sourcedir $rpm_sources" \
  --define "pkg_version $rpm_ver" \
  --define "_rpmdir $root/dist"

if [ -f "dist/x86_64/dori-${rpm_ver}-1.x86_64.rpm" ]; then
  mv "dist/x86_64/dori-${rpm_ver}-1.x86_64.rpm" "dist/dori-${version}-1.x86_64.rpm"
  rmdir dist/x86_64 2>/dev/null || true
fi
echo "RPM built at: dist/dori-${version}-1.x86_64.rpm"
