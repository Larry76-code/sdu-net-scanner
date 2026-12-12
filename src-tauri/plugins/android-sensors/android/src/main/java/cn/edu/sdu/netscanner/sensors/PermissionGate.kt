package cn.edu.sdu.netscanner.sensors

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.pm.PackageManager
import android.location.LocationManager
import android.os.Build
import androidx.core.content.ContextCompat
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject

/**
 * 运行时权限与传感器可用性判定。
 *
 * - 定位（ACCESS_FINE_LOCATION）是 WiFi 扫描拿到 SSID/BSSID 与 CellInfo 的前提；
 * - API 33+ 额外需要 NEARBY_WIFI_DEVICES（周边设备运行时权限）；
 * - 定位服务关闭时 WiFi 扫描结果同样被系统屏蔽：按 denied 降级并如实上报。
 */
internal object PermissionGate {
    /** 当前平台需要申请的运行时权限（按 API 版本裁剪）。 */
    fun runtimePermissions(): Array<String> {
        val permissions = mutableListOf(
            Manifest.permission.ACCESS_FINE_LOCATION,
            Manifest.permission.ACCESS_COARSE_LOCATION,
        )
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            permissions.add(Manifest.permission.NEARBY_WIFI_DEVICES)
        }
        return permissions.toTypedArray()
    }

    fun granted(activity: Activity, permission: String): Boolean =
        ContextCompat.checkSelfPermission(activity, permission) == PackageManager.PERMISSION_GRANTED

    /** 精确定位权限（WiFi SSID/BSSID、CellInfo 的硬前提）。 */
    fun hasFineLocation(activity: Activity): Boolean =
        granted(activity, Manifest.permission.ACCESS_FINE_LOCATION)

    /** WiFi 扫描所需权限：精确定位 +（API 33+）周边 WiFi 设备。 */
    fun hasWifiScan(activity: Activity): Boolean {
        if (!hasFineLocation(activity)) {
            return false
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            return granted(activity, Manifest.permission.NEARBY_WIFI_DEVICES)
        }
        return true
    }

    /** 系统定位服务是否开启（关闭时系统会隐藏扫描结果）。 */
    fun locationServiceEnabled(activity: Activity): Boolean {
        val manager = activity.getSystemService(Context.LOCATION_SERVICE) as? LocationManager
            ?: return false
        return try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                manager.isLocationEnabled
            } else {
                @Suppress("DEPRECATION")
                manager.isProviderEnabled(LocationManager.GPS_PROVIDER) ||
                    manager.isProviderEnabled(LocationManager.NETWORK_PROVIDER)
            }
        } catch (_: Throwable) {
            false
        }
    }

    /** 权限状态上报（requestRuntimePermissions 的结果，便于 Rust 日志/降级判断）。 */
    fun statePayload(activity: Activity): JSObject {
        val payload = JSObject()
        val permissions = JSArray()
        for (permission in runtimePermissions()) {
            val item = JSObject()
            item.put("name", permission)
            item.put("granted", granted(activity, permission))
            permissions.put(item)
        }
        payload.put("permissions", permissions)
        payload.put("location", hasFineLocation(activity))
        payload.put("wifi_scan", hasWifiScan(activity))
        payload.put("location_service", locationServiceEnabled(activity))
        return payload
    }
}
