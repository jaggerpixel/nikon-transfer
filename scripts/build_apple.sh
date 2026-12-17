#!/usr/bin/env bash
set -euo pipefail

# 编译 Rust 共享核心为 macOS 静态库（若已安装双架构则打 Universal，否则打本机原生架构），
# 生成 Swift UniFFI 绑定并打包 NikonTransfer.app
ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
APPLE_DIR="$ROOT_DIR/apple"
APPLE_GEN_DIR="$APPLE_DIR/Generated"
CNIKON_INC="$APPLE_GEN_DIR/CNikonFfi/include"
CNIKON_SRC="$APPLE_GEN_DIR/CNikonFfi"

mkdir -p "$APPLE_GEN_DIR" "$CNIKON_INC"
cd "$ROOT_DIR"

HOST_ARCH="$(uname -m)"
if [[ "$HOST_ARCH" == "arm64" ]]; then
  HOST_TARGET="aarch64-apple-darwin"
else
  HOST_TARGET="x86_64-apple-darwin"
fi

echo "[1/5] 编译 Rust 核心库..."
cargo build --release -p nikon-ffi -p nikon-cli

INSTALLED_TARGETS="$(rustup target list --installed 2>/dev/null || true)"
if echo "$INSTALLED_TARGETS" | grep -q "aarch64-apple-darwin" && \
   echo "$INSTALLED_TARGETS" | grep -q "x86_64-apple-darwin"; then
  echo "检测到双架构工具链，构建 Universal 静态库 (arm64 + x86_64)..."
  cargo build --release -p nikon-ffi --target aarch64-apple-darwin
  cargo build --release -p nikon-ffi --target x86_64-apple-darwin
  lipo -create \
    "$ROOT_DIR/target/aarch64-apple-darwin/release/libnikon_ffi.a" \
    "$ROOT_DIR/target/x86_64-apple-darwin/release/libnikon_ffi.a" \
    -output "$APPLE_GEN_DIR/libnikon_ffi.a"
else
  echo "仅使用本机架构 ($HOST_TARGET) 构建静态库..."
  cp "$ROOT_DIR/target/release/libnikon_ffi.a" "$APPLE_GEN_DIR/libnikon_ffi.a"
fi

echo "[2/5] 生成 Swift UniFFI 绑定与 C modulemap..."
cargo run --release -p nikon-ffi --bin uniffi-bindgen -- \
  generate --library "$ROOT_DIR/target/release/libnikon_ffi.dylib" \
  --language swift \
  --out-dir "$APPLE_GEN_DIR"

cp "$APPLE_GEN_DIR/nikon_ffiFFI.h" "$CNIKON_INC/nikon_ffiFFI.h"
cat > "$CNIKON_INC/module.modulemap" <<'EOF'
module nikon_ffiFFI {
    header "nikon_ffiFFI.h"
    export *
}
EOF
touch "$CNIKON_SRC/shim.c"

echo "[3/5] 编译并链接 macOS SwiftUI 客户端 (已真实链接 libnikon_ffi.a)..."
SDK_PATH="$(xcrun --show-sdk-path)"
APP_DIR="$APPLE_DIR/build/NikonTransfer.app"
rm -rf "$APP_DIR"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources"
cp "$APPLE_DIR/Info.plist" "$APP_DIR/Contents/Info.plist"
plutil -lint "$APP_DIR/Contents/Info.plist"
printf 'APPL????' > "$APP_DIR/Contents/PkgInfo"

if [[ "$HOST_ARCH" == "arm64" ]]; then
  SWIFT_TARGET="arm64-apple-macos14.0"
else
  SWIFT_TARGET="x86_64-apple-macos14.0"
fi

swiftc \
  -sdk "$SDK_PATH" \
  -target "$SWIFT_TARGET" \
  -swift-version 5 \
  -parse-as-library \
  -O \
  -import-objc-header "$APPLE_GEN_DIR/nikon_ffiFFI.h" \
  -I "$CNIKON_INC" \
  -L "$APPLE_GEN_DIR" \
  -lnikon_ffi \
  -framework SwiftUI \
  -framework AppKit \
  -framework CoreImage \
  -framework ImageIO \
  -framework UniformTypeIdentifiers \
  -framework Network \
  -framework SystemConfiguration \
  -o "$APP_DIR/Contents/MacOS/NikonTransferApp" \
  "$APPLE_DIR/Sources/NikonTransferApp/"*.swift \
  "$APPLE_GEN_DIR/nikon_ffi.swift"

echo "[4/5] 对本地应用进行 Ad-hoc 签名以保证本地网络权限生效..."
xattr -cr "$APP_DIR" || true
codesign --force --deep --sign - "$APP_DIR"
touch "$APP_DIR"

echo "[5/5] 完成! 可运行真实连接版 macOS 应用: $APP_DIR"
