#!/bin/sh
# release.sh: the archive and the Homebrew formula of the version in Cargo.toml, in dist/, with
# the text of the release, from CHANGELOG.md. Publishes nothing.
set -eu
cd "$(dirname "$0")/../.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
# first: a version with no text there is not released
notes=$(sh just/changelog/changelog.sh notes "$version")
name=aloud-$version-arm64.tar.gz
rm -rf dist/aloud dist/aloud-*.tar.gz dist/aloud.rb dist/notes.md && mkdir -p dist/aloud
cp target/release/aloud README.md LICENSE THIRD-PARTY.md dist/aloud/
cp vendor/tinyasr/LICENSE dist/aloud/LICENSE-tinyasr
cp -R skills dist/aloud/
# no name of whoever built it
tar -czf "dist/$name" --uid 0 --gid 0 --uname "" --gname "" -C dist aloud
rm -r dist/aloud
sum=$(shasum -a 256 "dist/$name" | cut -d' ' -f1)
sed -e "s/@VERSION@/$version/g" -e "s/@SHA256@/$sum/" just/release/aloud.rb.in > dist/aloud.rb
printf '%s\n' "$notes" > dist/notes.md
ls -lh dist
