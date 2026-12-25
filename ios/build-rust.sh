#!/bin/sh
# Builds libglass_ios.a for what Xcode is building (a phone or the simulator), into
# ios/build/<platform>. Run by the Xcode project before it links.
set -eu
cd "$(dirname "$0")/.."
# Xcode starts scripts without the shell's PATH.
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
platform=${PLATFORM_NAME:-iphoneos}
case $platform in
  iphoneos) target=aarch64-apple-ios ;;
  iphonesimulator) target=aarch64-apple-ios-sim ;;
  *) echo "error: no Rust target for $platform" >&2; exit 1 ;;
esac
export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-17.0}"
# Build scripts run on the Mac: the phone's SDK, which Xcode exports, would break their linking.
# (cc and rustc find the phone's own by themselves.)
unset SDKROOT
# Said outright, because cargo's own settings can move it.
out=${CARGO_TARGET_DIR:-target}
# Always optimized: an unoptimized viewer would make the delay look worse than it is.
cargo build --release --locked -p glass-ios --target "$target" --target-dir "$out"
mkdir -p "ios/build/$platform"
cp "$out/$target/release/libglass_ios.a" "ios/build/$platform/"
