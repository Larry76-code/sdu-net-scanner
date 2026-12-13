package cn.edu.sdu.netscanner.sensors

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.provider.Settings
import app.tauri.annotation.Command
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

/**
 * Android 平台采集插件（Tauri 2 移动插件；Rust 通过 run_mobile_plugin 调用）。
 *
 * 命令：
 * - requestRuntimePermissions：申请定位/周边 WiFi 运行时权限（结果经 permissionsResult 返回）；
 * - wifiSnapshot / connectivity / systemSnapshot / cellInfo / locationFix：只读采集；
 * - openSettings：修复项「去设置中修改」引导（Intent API，不调用系统命令）。
 */
@TauriPlugin
class AndroidSensorsPlugin(private val activity: Activity) : Plugin(activity) {

    /** 申请运行时权限；已全部授予时立即返回当前状态。 */
    @Command
    fun requestRuntimePermissions(invoke: Invoke) {
        val permissions = PermissionGate.runtimePermissions()
        val missing = permissions.filter { !PermissionGate.granted(activity, it) }
        if (missing.isEmpty()) {
            invoke.resolve(PermissionGate.statePayload(activity))
            return
        }
        val handle = handle
        if (handle == null) {
            invoke.reject("Android 采集插件尚未初始化")
            return
        }
        try {
            handle.requestPermissions(invoke, missing.toTypedArray(), "permissionsResult")
        } catch (t: Throwable) {
            invoke.reject(t.message ?: t.toString())
        }
    }

    /** 权限申请结果回调（invoke 与 requestRuntimePermissions 相同，直接 resolve 状态）。 */
    @PermissionCallback
    fun permissionsResult(invoke: Invoke) {
        invoke.resolve(PermissionGate.statePayload(activity))
    }

    @Command
    fun wifiSnapshot(invoke: Invoke) = respond(invoke) { WifiCollector.snapshot(activity) }

    @Command
    fun connectivity(invoke: Invoke) = respond(invoke) { ConnectivityCollector.snapshot(activity) }

    @Command
    fun systemSnapshot(invoke: Invoke) = respond(invoke) { SystemCollector.snapshot(activity) }

    @Command
    fun cellInfo(invoke: Invoke) = respond(invoke) { TelephonyCollector.collect(activity) }

    /** 定位为异步采集（最多 6s，超时回退最近已知位置）。 */
    @Command
    fun locationFix(invoke: Invoke) {
        try {
            LocationCollector.collect(activity) { payload -> invoke.resolve(payload) }
        } catch (t: Throwable) {
            invoke.reject(t.message ?: t.toString())
        }
    }

    /** 修复项引导：跳到对应系统设置页（Intent API；不尝试直接修改系统设置）。 */
    @Command
    fun openSettings(invoke: Invoke) {
        val target = invoke.getArgs().getString("target") ?: ""
        val action = when (target) {
            "clock" -> Settings.ACTION_DATE_SETTINGS
            "proxy", "dns" -> Settings.ACTION_WIFI_SETTINGS
            else -> Settings.ACTION_SETTINGS
        }
        try {
            val intent = Intent(action).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            activity.startActivity(intent)
            val payload = JSObject()
            payload.put("opened", true)
            payload.put("action", action)
            invoke.resolve(payload)
        } catch (_: ActivityNotFoundException) {
            try {
                activity.startActivity(
                    Intent(Settings.ACTION_SETTINGS).apply { addFlags(Intent.FLAG_ACTIVITY_NEW_TASK) },
                )
                val payload = JSObject()
                payload.put("opened", true)
                payload.put("action", Settings.ACTION_SETTINGS)
                invoke.resolve(payload)
            } catch (t: Throwable) {
                invoke.reject(t.message ?: t.toString())
            }
        } catch (t: Throwable) {
            invoke.reject(t.message ?: t.toString())
        }
    }

    private inline fun respond(invoke: Invoke, block: () -> JSObject) {
        try {
            invoke.resolve(block())
        } catch (t: Throwable) {
            invoke.reject(t.message ?: t.toString())
        }
    }
}
