#!/bin/sh
# Builds dist/easydb-<version>-<platform>.tar.gz and its checksum. Publishes nothing.
# Run scripts/test.sh first. docs/RELEASING.md has the whole procedure.
set -eu
cd "$(dirname "$0")/.."
scripts/check-files.sh
if [ -n "$(git status --porcelain)" ]; then
  echo "Commit your changes first, so that the archive matches a commit." >&2
  exit 1
fi
npm --prefix dashboard ci --no-fund --no-audit
npm --prefix dashboard run build

# Error messages contain source paths. Without this they would show the builder's home folder.
cargo_home=${CARGO_HOME:-$HOME/.cargo}
export RUSTFLAGS="--remap-path-prefix=$cargo_home=/cargo --remap-path-prefix=$PWD=/easydb"
export CARGO_TARGET_DIR="$PWD/target/dist"
cargo build --release --locked -p easydb

version=$(target/dist/release/easydb version | cut -d' ' -f2)
name="easydb-$version-$(rustc --print host-tuple)"
rm -rf "dist/$name" "dist/$name.tar.gz" "dist/$name.tar.gz.sha256"
mkdir -p "dist/$name"
git archive HEAD ./*.md LICENSE docs examples sdk/js | tar -xf - -C "dist/$name"
cp target/dist/release/easydb "dist/$name/"
strip "dist/$name/easydb"
node scripts/licenses.mjs > "dist/$name/THIRD_PARTY_LICENSES.txt"

if grep -aq "$HOME" "dist/$name/easydb" "dist/$name/THIRD_PARTY_LICENSES.txt"; then
  echo "The archive would contain the path of your home folder." >&2
  exit 1
fi
"dist/$name/easydb" version
time=$(git log -1 --format=%ct)
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$time" -C dist -cf - "$name" | gzip -n > "dist/$name.tar.gz"
rm -r "dist/$name"
(cd dist && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256" && cat "$name.tar.gz.sha256")
