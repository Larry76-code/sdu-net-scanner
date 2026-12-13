package cn.edu.sdu.netscanner.sensors

import android.app.Activity
import android.content.Context
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Build
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import java.net.Inet4Address
import java.net.Inet6Address
import java.net.NetworkInterface
import java.util.Locale

/**
 * 网卡/路由/代理/Private DNS 采集（architecture §3.2：NetworkInterface +
 * ConnectivityManager/LinkProperties）。
 *
 * 输出结构与平台层 AdapterSnapshot/RouteSnapshot/ProxyInfo 对齐（snake_case）。
 * 只读采集，不修改任何系统设置、不调用系统命令。
 */
internal object ConnectivityCollector {
    fun snapshot(activity: Activity): JSObject {
        val payload = JSObject()
        val adapters = JSArray()
        val routes = JSArray()
        payload.put("adapters", adapters)
        payload.put("routes", routes)
        val manager = activity.applicationContext
            .getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
            ?: return payload

        val seenInterfaces = mutableSetOf<String>()
        var proxy: JSObject? = null
        var privateDns: JSObject? = null
        val activeNetwork = try {
            manager.activeNetwork
        } catch (_: Throwable) {
            null
        }
        val networks: Array<Network> = try {
            manager.allNetworks
        } catch (_: Throwable) {
            emptyArray()
        }
        for (network in networks) {
            val link = try {
                manager.getLinkProperties(network)
            } catch (_: Throwable) {
                null
            } ?: continue
            val capabilities = try {
                manager.getNetworkCapabilities(network)
            } catch (_: Throwable) {
                null
            } ?: continue
            val iface = link.interfaceName ?: "net" + network.networkHandle
            if (!seenInterfaces.add(iface)) {
                continue
            }
            adapters.put(adapterEntry(link, capabilities, iface))
            appendRoutes(link, iface, routes)
            if (network == activeNetwork) {
                proxy = proxyEntry(link)
                privateDns = privateDnsEntry(link)
            }
        }
        if (proxy != null) {
            payload.put("proxy", proxy)
        }
        payload.put("private_dns", privateDns ?: JSObject().apply {
            put("detected", false)
            put("evidence", JSArray())
        })
        return payload
    }

    private fun adapterEntry(
        link: LinkProperties,
        capabilities: NetworkCapabilities,
        iface: String,
    ): JSObject {
        val entry = JSObject()
        entry.put("name", iface)
        entry.put("description", describe(capabilities))
        entry.put("adapter_type", adapterType(capabilities))
        macOf(iface)?.let { entry.put("mac", it) }
        entry.put("status", "up")
        val downstreamKbps = capabilities.linkDownstreamBandwidthKbps
        if (downstreamKbps > 0) {
            entry.put("link_speed_kbps", downstreamKbps.toLong())
        }
        entry.put("mtu", link.mtu)
        entry.put("is_virtual", isVirtual(capabilities, iface))
        val defaultGateway = defaultGateway(link)
        entry.put("ipv4", ipv4Entries(link, defaultGateway))
        entry.put("ipv6", ipv6Entries(link))
        entry.put("gateways", gateways(link))
        // org.json 的 JSObject.put 不会把 Java List 自动转 JSON 数组，必须显式包 JSArray。
        entry.put("dns", jsonArrayOf(link.dnsServers.mapNotNull { it.hostAddress }))
        entry.put("if_index", interfaceIndex(iface))
        return entry
    }

    private fun ipv4Entries(link: LinkProperties, defaultGateway: String?): JSArray {
        val array = JSArray()
        var gatewayAssigned = false
        for (linkAddress in link.linkAddresses) {
            val address = linkAddress.address
            if (address !is Inet4Address) {
                continue
            }
            val host = address.hostAddress ?: continue
            val entry = JSObject()
            entry.put("address", host)
            entry.put("prefix", linkAddress.prefixLength)
            if (!gatewayAssigned && defaultGateway != null) {
                entry.put("gateway", defaultGateway)
                gatewayAssigned = true
            }
            array.put(entry)
        }
        return array
    }

    private fun ipv6Entries(link: LinkProperties): JSArray {
        val array = JSArray()
        for (linkAddress in link.linkAddresses) {
            val address = linkAddress.address
            if (address !is Inet6Address) {
                continue
            }
            address.hostAddress?.let { array.put(it) }
        }
        return array
    }

    private fun gateways(link: LinkProperties): JSArray {
        val array = JSArray()
        val seen = mutableSetOf<String>()
        for (route in link.routes) {
            val gateway = route.gateway?.hostAddress ?: continue
            if (seen.add(gateway)) {
                array.put(gateway)
            }
        }
        return array
    }

    private fun defaultGateway(link: LinkProperties): String? =
        link.routes.firstOrNull { route ->
            route.isDefaultRoute && route.gateway is Inet4Address
        }?.gateway?.hostAddress

    private fun appendRoutes(link: LinkProperties, iface: String, routes: JSArray) {
        for (route in link.routes) {
            // SDK 36+ 的 RouteInfo.getDestination() 返回 IpPrefix（地址 + 前缀长度）。
            val prefix = try {
                route.destination
            } catch (_: Throwable) {
                null
            } ?: continue
            val entry = JSObject()
            entry.put("dst", (prefix.address?.hostAddress ?: "") + "/" + prefix.prefixLength)
            route.gateway?.hostAddress?.let { entry.put("gateway", it) }
            entry.put("iface", iface)
            // Android 公共 API（SDK 36/37）不再暴露 RouteInfo.metric：如实置 0（报告不伪造）。
            entry.put("metric", 0)
            routes.put(entry)
        }
    }

    private fun proxyEntry(link: LinkProperties): JSObject? {
        val proxy = link.httpProxy ?: return null
        val entry = JSObject()
        entry.put("enabled", true)
        entry.put("type", if (proxy.pacFileUrl != null) "pac" else "http")
        entry.put("host", proxy.host ?: "")
        entry.put("port", proxy.port.coerceAtLeast(0))
        entry.put("pac", proxy.pacFileUrl?.toString() ?: "")
        entry.put("sources", jsonArrayOf(listOf("link_properties")))
        return entry
    }

    private fun privateDnsEntry(link: LinkProperties): JSObject {
        val entry = JSObject()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            val active = try {
                link.isPrivateDnsActive
            } catch (_: Throwable) {
                false
            }
            entry.put("detected", active)
            val evidence = JSArray()
            if (active) {
                val server = try {
                    link.privateDnsServerName
                } catch (_: Throwable) {
                    null
                }
                evidence.put("private_dns:" + (server ?: "auto"))
            }
            entry.put("evidence", evidence)
        } else {
            entry.put("detected", false)
            entry.put("evidence", JSArray())
        }
        return entry
    }

    private fun adapterType(capabilities: NetworkCapabilities): String = when {
        capabilities.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> "wifi"
        capabilities.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> "ethernet"
        capabilities.hasTransport(NetworkCapabilities.TRANSPORT_VPN) -> "vpn"
        else -> "other"
    }

    private fun describe(capabilities: NetworkCapabilities): String = buildString {
        if (capabilities.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) append("wifi")
        if (capabilities.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)) {
            if (isNotEmpty()) append("+")
            append("cellular")
        }
        if (capabilities.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)) {
            if (isNotEmpty()) append("+")
            append("ethernet")
        }
        if (capabilities.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) {
            if (isNotEmpty()) append("+")
            append("vpn")
        }
        if (isEmpty()) append("android")
    }

    private fun isVirtual(capabilities: NetworkCapabilities, iface: String): Boolean {
        if (capabilities.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) {
            return true
        }
        val name = iface.lowercase(Locale.US)
        return name.startsWith("tun") || name.startsWith("tap") || name.startsWith("dummy")
    }

    private fun macOf(iface: String): String? = try {
        val hardware = NetworkInterface.getByName(iface)?.hardwareAddress
        if (hardware == null || hardware.isEmpty()) {
            null
        } else {
            hardware.joinToString(":") { String.format(Locale.US, "%02X", it) }
        }
    } catch (_: Throwable) {
        null
    }

    private fun interfaceIndex(iface: String): Int = try {
        NetworkInterface.getByName(iface)?.index ?: 0
    } catch (_: Throwable) {
        0
    }
}
