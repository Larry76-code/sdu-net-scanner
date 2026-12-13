package cn.edu.sdu.netscanner.sensors

import android.app.Activity
import android.content.Context
import android.location.Location
import android.location.LocationManager
import android.os.Build
import android.os.CancellationSignal
import android.os.Handler
import android.os.Looper
import app.tauri.plugin.JSObject
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import java.util.concurrent.atomic.AtomicBoolean

/**
 * 系统定位（GPS/网络，最多 8s；architecture §3.5）。
 *
 * 一次前台定位：先尝试 getCurrentLocation（API 30+，GPS/网络任一先到即返回），
 * 超时后回退最近一次已知位置；权限拒绝/定位服务关闭如实返回 reason 供报告降级标注。
 * 坐标整数化：lat_e6/lng_e6（1e-6 度）、accuracy_dm（分米）。
 */
internal object LocationCollector {
    private const val FIX_TIMEOUT_MS = 6_000L
    private val PROVIDERS = listOf(LocationManager.GPS_PROVIDER, LocationManager.NETWORK_PROVIDER)

    fun collect(activity: Activity, resolve: (JSObject) -> Unit) {
        if (!PermissionGate.hasFineLocation(activity)) {
            resolve(failure("denied"))
            return
        }
        if (!PermissionGate.locationServiceEnabled(activity)) {
            resolve(failure("disabled"))
            return
        }
        val manager = activity.getSystemService(Context.LOCATION_SERVICE) as? LocationManager
        if (manager == null) {
            resolve(failure("no_hardware"))
            return
        }
        val lastKnown = lastKnown(manager)
        val done = AtomicBoolean(false)
        val mainHandler = Handler(Looper.getMainLooper())
        val signal = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) CancellationSignal() else null
        lateinit var timeout: Runnable
        val finish: (Location?) -> Unit = { location ->
            if (done.compareAndSet(false, true)) {
                try {
                    signal?.cancel()
                } catch (_: Throwable) {
                    // 忽略取消异常。
                }
                mainHandler.removeCallbacks(timeout)
                val selected = location ?: lastKnown
                resolve(if (selected != null) success(selected) else failure("timeout"))
            }
        }
        timeout = Runnable { finish(null) }
        mainHandler.postDelayed(timeout, FIX_TIMEOUT_MS)

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && signal != null) {
            var requested = false
            for (provider in PROVIDERS) {
                try {
                    if (!manager.isProviderEnabled(provider)) {
                        continue
                    }
                    manager.getCurrentLocation(provider, signal, activity.mainExecutor) { location ->
                        finish(location)
                    }
                    requested = true
                } catch (_: Throwable) {
                    // 单个 provider 不可用不影响其它 provider。
                }
            }
            if (!requested) {
                finish(null)
            }
        } else {
            // API <30：不注册长时间监听（一次前台采集），直接使用最近已知位置。
            finish(null)
        }
    }

    private fun lastKnown(manager: LocationManager): Location? {
        var newest: Location? = null
        for (provider in PROVIDERS) {
            val location = try {
                manager.getLastKnownLocation(provider)
            } catch (_: Throwable) {
                null
            } ?: continue
            if (newest == null || location.time > newest!!.time) {
                newest = location
            }
        }
        return newest
    }

    private fun success(location: Location): JSObject {
        val payload = JSObject()
        payload.put("available", true)
        val fix = JSObject()
        fix.put("source", "system")
        fix.put("lat_e6", Math.round(location.latitude * 1_000_000.0))
        fix.put("lng_e6", Math.round(location.longitude * 1_000_000.0))
        if (location.hasAccuracy()) {
            fix.put("accuracy_dm", Math.round(location.accuracy.toDouble() * 10.0))
        }
        fix.put("timestamp", rfc3339(location.time))
        payload.put("fix", fix)
        return payload
    }

    private fun failure(reason: String): JSObject {
        val payload = JSObject()
        payload.put("available", false)
        payload.put("reason", reason)
        return payload
    }

    private fun rfc3339(epochMillis: Long): String {
        val format = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'Z'", Locale.US)
        format.timeZone = TimeZone.getTimeZone("UTC")
        return format.format(Date(epochMillis))
    }
}
