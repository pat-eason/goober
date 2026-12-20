#!/usr/bin/env bash
# Makes a Goober.app for this Mac, with its engine inside, and a disk image of
# it. Needs no account with Apple. See docs/INSTALL.md.
#
#   pnpm package         dist/mac-arm64/Goober.app and dist/Goober.dmg
#   pnpm package:soak    "dist-soak/mac-arm64/Goober Test.app", for tests only:
#                        the engine has scripted providers, and the app works in
#                        a temporary directory and nowhere else
#
# Starts neither of them, installs nothing, and changes nothing outside of this
# repository.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
variant=release
output=dist
name=Goober
features=()
if [ "${1:-}" = --soak ]; then
  variant=test
  output=dist-soak
  name="Goober Test"
  features=(--features test-providers)
elif [ $# -gt 0 ]; then
  echo "usage: package.sh [--soak]" >&2
  exit 2
fi
if [ "$(uname -sm)" != "Darwin arm64" ]; then
  echo "package: needs a Mac with Apple silicon" >&2
  exit 1
fi
began=$(date +%s)
work="$root/app/dist/package"
rm -rf "$work"
mkdir -p "$work/resources/bin"

scripts/get-electron.sh >/dev/null

echo "package: building the engine"
# Paths of whoever builds it would be in the programs otherwise.
remap="--remap-path-prefix=$root=goober --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo --remap-path-prefix=$(rustc --print sysroot)=rust"
target="$root/target/package-$variant"
# With the target named, build scripts and macros don't get those flags.
compile() {
  RUSTFLAGS="$remap" cargo build --release --locked --quiet \
    --target aarch64-apple-darwin --target-dir "$target" "$@"
}
# One after the other: with both named, cargo quietly drops a feature of one.
compile -p goober-engine ${features[@]+"${features[@]}"}
compile -p goober-hook
# Two builds of the same source are the same file, so the app can tell whether
# the engine that runs is its own.
build=$(shasum -a 256 "$target/aarch64-apple-darwin/release/goober-engine" | cut -c1-64)
for program in goober-engine goober-hook; do
  cp "$target/aarch64-apple-darwin/release/$program" "$work/resources/bin/"
  codesign --sign - --force --options runtime \
    --identifier "app.goober.${program#goober-}" \
    "$work/resources/bin/$program" 2>/dev/null
done

echo "package: building the app"
GOOBER_ENGINE_BUILD=$build node app/bundle.ts "$variant" dist/package \
  >"$work/bundle.log" 2>&1 || { cat "$work/bundle.log" >&2; exit 1; }
node scripts/licenses.ts "$work/packages.json" "$work/resources/licenses"

echo "package: putting it together"
rm -rf "$root/$output"
overrides=()
if [ "$variant" = test ]; then
  # Another id, so macOS never takes it for the one that somebody has installed.
  overrides=(-c.appId=app.goober.desktop.test "-c.productName=$name"
    "-c.directories.output=../$output")
fi
version=$(node -p 'require("./app/node_modules/electron/package.json").version')
# The Electron that is here already, so nothing is downloaded.
pnpm -C app exec electron-builder --mac --arm64 --config electron-builder.yml \
  -c.electronDist="$(cd app/node_modules/electron/dist && pwd -P)" \
  -c.electronVersion="$version" \
  -c.buildVersion="$(git rev-parse --short HEAD)" \
  ${overrides[@]+"${overrides[@]}"} >"$work/package.log" 2>&1 ||
  { cat "$work/package.log" >&2; exit 1; }
app="$root/$output/mac-arm64/$name.app"
rm -f "$root/$output"/builder-*.yml

scripts/check-bundle.sh "$app"

if [ "$variant" = release ]; then
  image=$work/image
  mkdir "$image"
  cp -Rc "$app" "$image/"
  ln -s /Applications "$image/Applications"
  hdiutil create -quiet -volname "$name" -srcfolder "$image" -format UDZO \
    -ov "$root/$output/$name.dmg"
  echo "package: $(du -sh "$root/$output/$name.dmg" | cut -f1 | tr -d ' ') $output/$name.dmg"
fi
echo "package: $(du -sh "$app" | cut -f1 | tr -d ' ') $output/mac-arm64/$name.app"
echo "package: took $(($(date +%s) - began)) s"
