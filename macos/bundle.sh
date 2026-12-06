#!/bin/sh
# Builds Toast.app (universal: Apple silicon + Intel) and Toast.dmg. Run on macOS.
set -eu
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --locked --target aarch64-apple-darwin
cargo build --release --locked --target x86_64-apple-darwin
rm -rf dist && mkdir -p dist/Toast.app/Contents/MacOS dist/Toast.app/Contents/Resources
lipo -create -output dist/Toast.app/Contents/MacOS/toast \
  target/aarch64-apple-darwin/release/toast target/x86_64-apple-darwin/release/toast
sed "s/VERSION/$VERSION/g" macos/Info.plist > dist/Toast.app/Contents/Info.plist
cp assets/toast.icns dist/Toast.app/Contents/Resources/toast.icns
# ad-hoc signature so Apple silicon will run it (not notarised: right-click > Open the first time)
codesign --force --deep --sign - dist/Toast.app
mkdir -p dist/dmg && cp -R dist/Toast.app dist/dmg/ && ln -s /Applications dist/dmg/Applications
hdiutil create -volname "Toast" -srcfolder dist/dmg -ov -format UDZO dist/Toast.dmg
echo "Built dist/Toast.app and dist/Toast.dmg ($VERSION)"
