#!/usr/bin/env bash
set -euo pipefail

# 编译 Rust 共享核心为 Android jniLibs (.so)，生成 Kotlin UniFFI 绑定并构建签名 APK
ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
ANDROID_DIR="$ROOT_DIR/android"
ANDROID_APP="$ANDROID_DIR/app"
JNI_DIR="$ANDROID_APP/src/main/jniLibs"
KT_GEN_DIR="$ANDROID_APP/build/generated/uniffi"
ENV_ROOT="$HOME/.local/android-env"

export PATH="$HOME/.cargo/bin:$PATH"
if [[ -n "${SSL_CERT_FILE:-}" && -z "${CARGO_HTTP_CAINFO:-}" ]]; then
  export CARGO_HTTP_CAINFO="$SSL_CERT_FILE"
fi
if [[ -z "${JAVA_HOME:-}" && -d "$ENV_ROOT/jdk17/Contents/Home" ]]; then
  export JAVA_HOME="$ENV_ROOT/jdk17/Contents/Home"
  export PATH="$JAVA_HOME/bin:$PATH"
fi
if [[ -z "${ANDROID_HOME:-}" && -d "$HOME/Library/Android/sdk" ]]; then
  export ANDROID_HOME="$HOME/Library/Android/sdk"
  export ANDROID_SDK_ROOT="$ANDROID_HOME"
fi

GRADLE_BIN="gradle"
if [[ -x "$ENV_ROOT/gradle/gradle-8.9/bin/gradle" ]]; then
  GRADLE_BIN="$ENV_ROOT/gradle/gradle-8.9/bin/gradle"
fi

NDK_HOME="$(ls -d "${ANDROID_HOME:-$HOME/Library/Android/sdk}/ndk/"* 2>/dev/null | sort -V | tail -n 1 || true)"
if [[ -z "$NDK_HOME" || ! -d "$NDK_HOME" ]]; then
  echo "错误：未找到 Android NDK，请确认已安装至 \$ANDROID_HOME/ndk/" >&2
  exit 1
fi
NDK_LLVM="$NDK_HOME/toolchains/llvm/prebuilt/darwin-x86_64/bin"
if [[ ! -d "$NDK_LLVM" ]]; then
  NDK_LLVM="$NDK_HOME/toolchains/llvm/prebuilt/darwin-arm64/bin"
fi

mkdir -p "$JNI_DIR/arm64-v8a" "$JNI_DIR/armeabi-v7a" "$KT_GEN_DIR" "$ANDROID_DIR/build"
cd "$ROOT_DIR"

echo "[1/5] 交叉编译 Rust 核心库 (arm64-v8a & armeabi-v7a)..."
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$NDK_LLVM/aarch64-linux-android26-clang"
export CC_aarch64_linux_android="$NDK_LLVM/aarch64-linux-android26-clang"
export AR_aarch64_linux_android="$NDK_LLVM/llvm-ar"
cargo build --release -p nikon-ffi --target aarch64-linux-android
cp "$ROOT_DIR/target/aarch64-linux-android/release/libnikon_ffi.so" "$JNI_DIR/arm64-v8a/libnikon_ffi.so"
"$NDK_LLVM/llvm-strip" --strip-unneeded "$JNI_DIR/arm64-v8a/libnikon_ffi.so" || true

export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="$NDK_LLVM/armv7a-linux-androideabi26-clang"
export CC_armv7_linux_androideabi="$NDK_LLVM/armv7a-linux-androideabi26-clang"
export AR_armv7_linux_androideabi="$NDK_LLVM/llvm-ar"
cargo build --release -p nikon-ffi --target armv7-linux-androideabi
cp "$ROOT_DIR/target/armv7-linux-androideabi/release/libnikon_ffi.so" "$JNI_DIR/armeabi-v7a/libnikon_ffi.so"
"$NDK_LLVM/llvm-strip" --strip-unneeded "$JNI_DIR/armeabi-v7a/libnikon_ffi.so" || true

echo "[2/5] 重新生成 Kotlin UniFFI 绑定..."
cargo build --release -p nikon-ffi
HOST_LIB="$ROOT_DIR/target/release/libnikon_ffi.dylib"
[[ -f "$HOST_LIB" ]] || HOST_LIB="$ROOT_DIR/target/release/libnikon_ffi.so"
cargo run --release -p nikon-ffi --bin uniffi-bindgen -- \
  generate --library "$HOST_LIB" \
  --language kotlin \
  --out-dir "$KT_GEN_DIR"

echo "[3/5] 同步本地云创配方库至 APK assets..."
if [[ -d "$HOME/Pictures/NikonRecipes" ]]; then
  rm -rf "$ANDROID_APP/src/main/assets/recipes"
  mkdir -p "$ANDROID_APP/src/main/assets/recipes"
  for cat in "Nikon Creators" "Color Grading" "NikonPC" "Third Party Creators"; do
    if [[ -d "$HOME/Pictures/NikonRecipes/$cat" ]]; then
      cp -R "$HOME/Pictures/NikonRecipes/$cat" "$ANDROID_APP/src/main/assets/recipes/"
    fi
  done
  python3 -c '
import pathlib
root = pathlib.Path("android/app/src/main/assets/recipes")
rows = []
for p in sorted(root.rglob("*")):
    if not p.is_file() or p.suffix.lower() not in (".np3", ".ncp"):
        continue
    rel = p.relative_to(root)
    parts = rel.parts
    cat = parts[0] if len(parts) >= 2 else "内置配方"
    sub = " / ".join(parts[1:-1]) if len(parts) >= 3 else ""
    ext = p.suffix.lstrip(".").upper()
    rows.append(f"{cat}\t{sub}\t{p.stem}\t{ext}\trecipes/{rel.as_posix()}")
pathlib.Path("android/app/src/main/assets/recipes_index.txt").write_text("\n".join(rows) + "\n", encoding="utf-8")
'
fi

echo "[4/5] 写入 local.properties 并使用 Gradle 编译 APK..."
cat > "$ANDROID_DIR/local.properties" <<EOF
sdk.dir=$ANDROID_HOME
EOF

GRADLE_ARGS=("assembleDebug" "--no-daemon")
TRUSTSTORE="$ENV_ROOT/cacerts-local"
if [[ -f "$TRUSTSTORE" ]]; then
  GRADLE_ARGS+=("-Djavax.net.ssl.trustStore=$TRUSTSTORE" "-Djavax.net.ssl.trustStorePassword=changeit")
fi
PROXY_URL="${HTTPS_PROXY:-${https_proxy:-${HTTP_PROXY:-${http_proxy:-}}}}"
if [[ -n "$PROXY_URL" ]]; then
  PROXY_CLEAN="${PROXY_URL#http://}"
  PROXY_CLEAN="${PROXY_CLEAN#https://}"
  PROXY_CLEAN="${PROXY_CLEAN%%/*}"
  P_HOST="${PROXY_CLEAN%:*}"
  P_PORT="${PROXY_CLEAN##*:}"
  if [[ -n "$P_HOST" && -n "$P_PORT" && "$P_HOST" != "$P_PORT" ]]; then
    GRADLE_ARGS+=("-Dhttp.proxyHost=$P_HOST" "-Dhttp.proxyPort=$P_PORT" "-Dhttps.proxyHost=$P_HOST" "-Dhttps.proxyPort=$P_PORT")
  fi
fi

cd "$ANDROID_DIR"
"$GRADLE_BIN" "${GRADLE_ARGS[@]}"

APK_SRC="$ANDROID_APP/build/outputs/apk/debug/app-debug.apk"
APK_OUT="$ANDROID_DIR/build/NikonTransfer-android.apk"
cp "$APK_SRC" "$APK_OUT"

echo "[5/5] 构建完成! 可直接安装到安卓手机的真实 APK:"
ls -lh "$APK_OUT"
