# 尼康无线传图软件（Android + macOS 跨平台版）

专注于**极速无线传图（Wi-Fi PTP/IP）**的跨平台客户端工程：

- **Rust 共享核心 (`crates/nikon-ptpip` + `crates/nikon-ffi`)**：一次实现全部尼康协议、零 GC 流式断点续传、NEF 内嵌预览提取；通过 **UniFFI** 统一暴露给 macOS Swift 与 Android Kotlin。
- **macOS 原生客户端 (`apple/`)**：SwiftUI + `Network.framework` (`NWBrowser` Bonjour mDNS 发现 `_ptp._tcp` / `_nikon._tcp`)，**已完成实机库 (`libnikon_ffi.a`) 链接与签名打包 (`apple/build/NikonTransfer.app`)**。
- **Android 原生客户端 (`android/`)**：Jetpack Compose + Material3 + `NsdManager` + Wi-Fi 进程路由绑定 (`bindProcessToNetwork`) + `MediaStore` 系统相册直存；已生成最新 Kotlin UniFFI 绑定 (`android/app/build/generated/uniffi/uniffi/nikon_ffi/nikon_ffi.kt`)，待安装 Android Studio/NDK 后执行 `./scripts/build_android.sh` 即可打包 APK。

---

## 核心技术特性

1. **发现与热点兼容**
   - 监听 `_ptp._tcp` 与 `_nikon._tcp` mDNS 服务，解析 `apps` (`PAIR`/`NSPP` 配对态 vs `NSCC` 传输态)、`guid`、`vid`、`pid`。
   - 手机/电脑直连相机自建热点且组播受限时，自动并行探测 `192.168.{1,0,4,100}.1:15740`。
   - Android 侧自动调用 `ConnectivityManager.bindProcessToNetwork`，防止连上无外网的相机热点时系统把 TCP 流量切回 5G/蜂窝网络。
2. **PTP/IP 双通道握手与配对持久化**
   - `15740` 端口建立 Command + Event 双通道（后台持续消耗 Event 防止相机阻塞并收集新拍通知）。
   - 支持首次 `0x952B` / `0x935A([0x2001])` 配对并持久化 16 字节 `initiator_guid`，后续重连免配对。
3. **毫秒级目录与 RAW 极速预览**
   - 自动切换媒体模式（`0x9435([0])`，回退 `0xD1F0=0`）。
   - 优先使用尼康 `0x9434` 极速目录协议（每张照片仅 16 字节，通过句柄高位直接区分 `NEF/JPG/MOV`），旧机型回退 `0x1007` + `0x1008`。
   - **NEF 秒开预览 (`nef_preview.rs`)**：先分片读取 NEF 文件头 64KiB（必要时扩展至 256KiB），解析 TIFF/EXIF IFD 与 SubIFD 偏移，仅拉取内嵌最大尺寸 JPEG 区间字节，无需下载整张几十 MB 的 RAW。
4. **高速稳定传输**
   - `0x9421` 获取 64 位精确大小（支持 >4GB 4K/8K 视频），通过 `0x9431`（回退 `0x101B`）分片写入 `.part` 临时文件并支持断点续传与中途取消。

---

## 常用运行与构建命令

### 1. 运行 Rust 单元测试与模拟相机端到端测试
```bash
export PATH="$HOME/.cargo/bin:$PATH"
cargo test --workspace
```

### 2. 直接运行已打包好的 macOS 客户端
```bash
open "/Users/tayloa/Downloads/尼康/apple/build/NikonTransfer.app"
```
如需重新编译打包：
```bash
./scripts/build_apple.sh
```

### 3. 命令行工具直连相机调试（已编译到 `target/release/nikon-cli`）
```bash
./target/release/nikon-cli probe
./target/release/nikon-cli pair 192.168.1.1
./target/release/nikon-cli list 192.168.1.1
./target/release/nikon-cli preview 192.168.1.1 0x01000001 ./preview.jpg
./target/release/nikon-cli download 192.168.1.1 0x01000001 ./downloads
```

### 4. 编译并打包 Android APK（需本机安装 Android Studio + NDK）
```bash
cargo install cargo-ndk
./scripts/build_android.sh
# 然后用 Android Studio 打开 ./android 点击 Run，或在装好 Gradle 后执行 gradle assembleDebug
```
