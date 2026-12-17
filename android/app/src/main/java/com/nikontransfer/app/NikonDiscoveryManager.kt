package com.nikontransfer.app

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import java.nio.charset.StandardCharsets
import java.util.concurrent.ConcurrentHashMap

enum class CameraMode(val label: String) {
    PAIRING("配对模式"),
    TRANSFER("传输/控制模式"),
    UNKNOWN("热点/直接连接")
}

data class DiscoveredCamera(
    val name: String,
    val host: String,
    val port: Int,
    val guid: String?,
    val mode: CameraMode,
    val isApFallback: Boolean,
) {
    val id: String get() = "$host:$port"
}

/**
 * Android 相机发现与热点 Wi-Fi 路由绑定管理器：
 * 1. 使用 MulticastLock + NsdManager 监听 `_ptp._tcp.` 与 `_nikon._tcp.`；
 * 2. 自动把进程默认网络绑定到当前 Wi-Fi，避免连接无外网的相机热点时流量被系统切走。
 */
class NikonDiscoveryManager(private val context: Context) {

    private val nsdManager = context.getSystemService(Context.NSD_SERVICE) as NsdManager
    private val wifiManager =
        context.applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
    private val connectivityManager =
        context.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager

    private var multicastLock: WifiManager.MulticastLock? = null
    private val activeListeners = mutableListOf<NsdManager.DiscoveryListener>()
    private val discoveredMap = ConcurrentHashMap<String, DiscoveredCamera>()

    /**
     * 绑定当前活动的 Wi-Fi 网络到本进程，解决手机连接相机无外网 AP 时 Socket 走蜂窝流量的问题
     */
    fun bindActiveWifiNetwork(): Boolean {
        for (network: Network in connectivityManager.allNetworks) {
            val caps = connectivityManager.getNetworkCapabilities(network) ?: continue
            if (caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) {
                return connectivityManager.bindProcessToNetwork(network)
            }
        }
        return false
    }

    fun clearNetworkBinding() {
        connectivityManager.bindProcessToNetwork(null)
    }

    fun startMdnsDiscovery(onChanged: (List<DiscoveredCamera>) -> Unit) {
        stopMdnsDiscovery()
        bindActiveWifiNetwork()

        multicastLock = wifiManager.createMulticastLock("nikon_ptpip_mdns").apply {
            setReferenceCounted(false)
            acquire()
        }

        listOf("_ptp._tcp.", "_nikon._tcp.").forEach { serviceType ->
            val listener = object : NsdManager.DiscoveryListener {
                override fun onDiscoveryStarted(regType: String) {}
                override fun onServiceFound(serviceInfo: NsdServiceInfo) {
                    resolveServiceInfo(serviceInfo, onChanged)
                }

                override fun onServiceLost(serviceInfo: NsdServiceInfo) {}
                override fun onDiscoveryStopped(serviceType: String) {}
                override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) {}
                override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {}
            }
            activeListeners += listener
            runCatching {
                nsdManager.discoverServices(serviceType, NsdManager.PROTOCOL_DNS_SD, listener)
            }
        }
    }

    fun stopMdnsDiscovery() {
        activeListeners.forEach { listener ->
            runCatching { nsdManager.stopServiceDiscovery(listener) }
        }
        activeListeners.clear()
        runCatching {
            if (multicastLock?.isHeld == true) {
                multicastLock?.release()
            }
        }
        multicastLock = null
    }

    @Suppress("DEPRECATION")
    private fun resolveServiceInfo(
        serviceInfo: NsdServiceInfo,
        onChanged: (List<DiscoveredCamera>) -> Unit,
    ) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            nsdManager.registerServiceInfoCallback(
                serviceInfo,
                context.mainExecutor,
                object : NsdManager.ServiceInfoCallback {
                    override fun onServiceInfoCallbackRegistrationFailed(errorCode: Int) {}
                    override fun onServiceUpdated(updated: NsdServiceInfo) {
                        val host = updated.hostAddresses.firstOrNull()?.hostAddress ?: return
                        recordResolved(updated.serviceName, host, updated.port, updated.attributes, onChanged)
                        runCatching { nsdManager.unregisterServiceInfoCallback(this) }
                    }

                    override fun onServiceLost() {}
                    override fun onServiceInfoCallbackUnregistered() {}
                }
            )
        } else {
            nsdManager.resolveService(
                serviceInfo,
                object : NsdManager.ResolveListener {
                    override fun onResolveFailed(info: NsdServiceInfo, errorCode: Int) {}
                    override fun onServiceResolved(resolved: NsdServiceInfo) {
                        val host = resolved.host?.hostAddress ?: return
                        recordResolved(resolved.serviceName, host, resolved.port, resolved.attributes, onChanged)
                    }
                }
            )
        }
    }

    private fun recordResolved(
        name: String,
        host: String,
        port: Int,
        attrs: Map<String, ByteArray>?,
        onChanged: (List<DiscoveredCamera>) -> Unit,
    ) {
        val txt = attrs.orEmpty().mapValues { (_, v) -> String(v, StandardCharsets.UTF_8) }
        val apps = txt["apps"]?.uppercase().orEmpty()
        val mode = when {
            apps.contains("PAIR") || apps.contains("NSPP") -> CameraMode.PAIRING
            apps.contains("NSCC") -> CameraMode.TRANSFER
            else -> CameraMode.UNKNOWN
        }
        val item = DiscoveredCamera(
            name = name,
            host = host,
            port = if (port > 0) port else 15740,
            guid = txt["guid"],
            mode = mode,
            isApFallback = false,
        )
        discoveredMap[item.id] = item
        onChanged(discoveredMap.values.sortedBy { it.name })
    }
}
