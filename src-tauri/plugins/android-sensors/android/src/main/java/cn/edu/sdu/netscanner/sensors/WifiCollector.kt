package cn.edu.sdu.netscanner.sensors

import android.app.Activity
import android.content.Context
import android.net.wifi.ScanResult
import android.net.wifi.WifiManager
import android.os.Build
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject

/**
 * WiFi 扫描与当前 AP 采集（architecture §3.2/§3.5）。
 *
 * 数据来源：WifiManager.getScanResults()（SSID/BSSID/RSSI/frequency/capabilities/
 * channelWidth/centerFreq/wifiStandard，API 30+ 提供标准与带宽）与 WifiInfo（当前 AP）。
 * 权限/定位服务不可用时按 denied 降级，不做任何系统命令调用。
 */
internal object WifiCollector {
    fun snapshot(activity: Activity): JSObject {
        val payload = JSObject()
        val manager = activity.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
        if (manager == null) {
            payload.put("scan_status", "no_hardware")
            payload.put("scan", JSArray())
            return payload
        }
        if (!PermissionGate.hasWifiScan(activity) || !PermissionGate.locationServiceEnabled(activity)) {
            payload.put("scan_status", "denied")
            payload.put("scan", JSArray())
            return payload
        }
        val results: List<ScanResult> = try {
            manager.scanResults ?: emptyList()
        } catch (_: Throwable) {
            emptyList()
        }
        val scan = JSArray()
        for (result in results.take(64)) {
            try {
                scan.put(scanEntry(result))
            } catch (_: Throwable) {
                // 单条 ROM 私有字段异常不影响整体扫描结果。
            }
        }
        payload.put("scan_status", "ok")
        payload.put("scan", scan)
        currentAp(manager, results)?.let { payload.put("current", it) }
        return payload
    }

    private fun currentAp(manager: WifiManager, results: List<ScanResult>): JSObject? {
        val info = try {
            manager.connectionInfo
        } catch (_: Throwable) {
            null
        } ?: return null
        val ssid = normalizeSsid(info.ssid)
        val bssid = info.bssid ?: return null
        if (bssid == "02:00:00:00:00:00" && ssid.isEmpty()) {
            return null
        }
        val match = results.firstOrNull { it.BSSID.equals(bssid, ignoreCase = true) }
        val frequency = info.frequency
        val band = bandOf(frequency)
        val entry = JSObject()
        entry.put("ssid", ssid)
        entry.put("bssid", bssid.uppercase())
        entry.put("rssi_dbm", info.rssi)
        entry.put("frequency_mhz", frequency)
        entry.put("channel", channelOf(frequency, band))
        entry.put("width_mhz", widthOf(match, frequency))
        entry.put("standard", standardOf(match, frequency))
        entry.put("security", securityOf(match?.capabilities ?: ""))
        @Suppress("DEPRECATION")
        val linkSpeedMbps = info.linkSpeed
        if (linkSpeedMbps > 0) {
            entry.put("link_speed_kbps", linkSpeedMbps.toLong() * 1000L)
        }
        return entry
    }

    private fun scanEntry(result: ScanResult): JSObject {
        val entry = JSObject()
        val ssid = normalizeSsid(result.SSID)
        val frequency = result.frequency
        val band = bandOf(frequency)
        entry.put("ssid", ssid)
        entry.put("bssid", (result.BSSID ?: "").uppercase())
        entry.put("rssi_dbm", result.level)
        entry.put("frequency_mhz", frequency)
        entry.put("band", band)
        entry.put("channel", channelOf(frequency, band))
        entry.put("width_mhz", widthOf(result, frequency))
        entry.put("standard", standardOf(result, frequency))
        entry.put("security", securityOf(result.capabilities))
        entry.put("hidden", ssid.isEmpty())
        // 中心频率为契约外采集增强（报告 WifiBss 不直接承载；用于带宽回算/诊断）。
        entry.put("center_freq_mhz", centerFreqOf(result, frequency))
        return entry
    }

    private fun normalizeSsid(raw: String?): String {
        val value = raw ?: return ""
        val trimmed = if (value.length >= 2 && value.startsWith('"') && value.endsWith('"')) {
            value.substring(1, value.length - 1)
        } else {
            value
        }
        return if (trimmed == "<unknown ssid>") "" else trimmed
    }

    private fun bandOf(frequencyMhz: Int): String = when {
        frequencyMhz in 2400..2500 -> "2.4G"
        frequencyMhz in 4900..5925 -> "5G"
        frequencyMhz in 5925..7125 -> "6G"
        else -> ""
    }

    private fun channelOf(frequencyMhz: Int, band: String): Int = when (band) {
        "2.4G" -> if (frequencyMhz == 2484) 14 else (frequencyMhz - 2407) / 5
        "5G" -> (frequencyMhz - 5000) / 5
        "6G" -> (frequencyMhz - 5950) / 5
        else -> 0
    }

    private fun centerFreqOf(result: ScanResult, frequencyMhz: Int): Int {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            try {
                val center = result.centerFreq0
                if (center > 0) {
                    return center
                }
            } catch (_: Throwable) {
                // 忽略：部分 ROM 隐藏 centerFreq。
            }
        }
        return frequencyMhz
    }

    /** 带宽（MHz）：优先 channelWidth；缺失时用中心频率与主频的差值回算。 */
    private fun widthOf(result: ScanResult?, frequencyMhz: Int): Int {
        if (result == null) {
            return 20
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            try {
                val width = result.channelWidth
                if (width > 0) {
                    return width
                }
            } catch (_: Throwable) {
                // 忽略，走中心频率回算。
            }
            try {
                val center = result.centerFreq0
                if (center > 0) {
                    val delta = kotlin.math.abs(center - frequencyMhz)
                    if (delta > 0) {
                        return 20 + delta * 2
                    }
                }
            } catch (_: Throwable) {
                // 忽略。
            }
        }
        return 20
    }

    private fun standardOf(result: ScanResult?, frequencyMhz: Int): String {
        if (result != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            try {
                return when (result.wifiStandard) {
                    ScanResult.WIFI_STANDARD_LEGACY ->
                        if (frequencyMhz < 2500) "11g" else "11a"
                    ScanResult.WIFI_STANDARD_11N -> "11n"
                    ScanResult.WIFI_STANDARD_11AC -> "11ac"
                    ScanResult.WIFI_STANDARD_11AX -> "11ax"
                    ScanResult.WIFI_STANDARD_11AD -> "11ad"
                    else -> {
                        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
                            result.wifiStandard == ScanResult.WIFI_STANDARD_11BE
                        ) {
                            "11be"
                        } else {
                            ""
                        }
                    }
                }
            } catch (_: Throwable) {
                // 忽略，返回空标准。
            }
        }
        return ""
    }

    /** capabilities（802.11 IE 摘要）-> 报告 security 文案。 */
    private fun securityOf(capabilities: String?): String {
        val caps = capabilities ?: return ""
        return when {
            caps.contains("WPA3") && caps.contains("EAP") -> "WPA3-Enterprise"
            caps.contains("WPA3") -> "WPA3"
            caps.contains("OWE") -> "OWE"
            caps.contains("RSN") && caps.contains("EAP") -> "WPA2-Enterprise"
            caps.contains("RSN") -> "WPA2"
            caps.contains("WPA") -> "WPA"
            caps.contains("WEP") -> "WEP"
            else -> "Open"
        }
    }
}
