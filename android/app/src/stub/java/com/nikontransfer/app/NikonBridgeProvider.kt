package com.nikontransfer.app

import java.net.InetSocketAddress
import java.net.Socket

/**
 * 未运行 `./scripts/build_android.sh` 编译 .so 前的占位提供者（保留热点探测，连接时给出构建指引）
 */
object NikonBridgeProvider {
    fun create(): NikonBridge = StubNikonBridge
}

private object StubNikonBridge : NikonBridge {
    private val apHosts = listOf("192.168.1.1", "192.168.0.1", "192.168.4.1", "192.168.100.1")

    override fun probeApGateways(timeoutMs: Int): List<DiscoveredCamera> {
        val found = mutableListOf<DiscoveredCamera>()
        for (host in apHosts) {
            val reachable = runCatching {
                Socket().use { sock ->
                    sock.connect(InetSocketAddress(host, 15740), timeoutMs)
                }
                true
            }.getOrDefault(false)
            if (reachable) {
                found += DiscoveredCamera(
                    name = "Nikon Camera AP ($host)",
                    host = host,
                    port = 15740,
                    guid = null,
                    mode = CameraMode.UNKNOWN,
                    isApFallback = true,
                )
            }
        }
        return found
    }

    override fun parseNp3Preset(bytes: ByteArray): ParsedNp3Preset {
        throw IllegalStateException(
            "尚未构建 Rust Android 原生库 (libnikon_ffi.so)。请先运行 ./scripts/build_android.sh 生成 .so 与 UniFFI 绑定。"
        )
    }

    override fun buildBuiltinPcDataset(
        name: String,
        baseId: Int,
        sharpening: Int,
        clarity: Int,
        contrast: Int,
        brightness: Int,
        saturation: Int,
        hue: Int,
    ): ByteArray {
        throw IllegalStateException(
            "尚未构建 Rust Android 原生库 (libnikon_ffi.so)。请先运行 ./scripts/build_android.sh 生成 .so 与 UniFFI 绑定。"
        )
    }

    override fun connect(
        host: String,
        port: Int,
        initiatorGuidHex: String,
        hostName: String,
    ): NikonSessionHandle {
        throw IllegalStateException(
            "尚未构建 Rust Android 原生库 (libnikon_ffi.so)。请先运行 ./scripts/build_android.sh 生成 .so 与 UniFFI 绑定。"
        )
    }
}
