#!/usr/bin/env bash
# Packs dist/Immersive-Bodies-<version>.zip. The plugin in release/plugins is built beforehand from this source.
set -euo pipefail
cd "$(dirname "$0")/.."
root="$PWD"
zip="$root/dist/Immersive-Bodies-$(cat release/VERSION).zip"
(cd release && sha256sum -c SHA256SUMS)
rm -rf dist
mkdir -p dist/pack/mods/body_studio/presets
cp -r release/plugins tools licences README.md CHANGELOG.md LICENSE dist/pack/
cp starter-presets/*.json dist/pack/mods/body_studio/presets/
(cd dist/pack && zip -qr "$zip" .)
rm -rf dist/pack
unzip -l "$zip"
