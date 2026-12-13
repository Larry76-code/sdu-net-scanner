package cn.edu.sdu.netscanner.sensors

import android.app.Activity
import android.app.ActivityManager
import android.content.Context
import android.os.BatteryManager
import android.os.Build
import android.os.Environment
import android.os.StatFs
import android.os.SystemClock
import app.tauri.plugin.JSObject
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone

/**
 * 系统信息快照（architecture §3.2/§6.5）。
 *
 * 全部只读：Build.*、ActivityManager、StatFs、BatteryManager、DisplayMetrics；
 * 整数字段（MB/GB/秒/百分比），不产生 float。CPU 型号优先 Build.SOC_MODEL。
 */
internal object SystemCollector {
    fun snapshot(activity: Activity): JSObject {
        val entry = JSObject()
        entry.put("os_name", "Android")
        entry.put("os_version", Build.VERSION.RELEASE ?: "")
        entry.put("os_build", Build.DISPLAY ?: Build.ID ?: "")
        entry.put("arch", arch())
        val timeZone = TimeZone.getDefault()
        entry.put("timezone", timeZone.id)
        entry.put("local_time", localTime())
        entry.put("utc_offset_min", timeZone.getOffset(System.currentTimeMillis()) / 60_000)
        entry.put("uptime_seconds", SystemClock.elapsedRealtime() / 1000L)
        addMemory(activity, entry)
        addDisk(entry)
        addBattery(activity, entry)
        entry.put("cpu_model", cpuModel())
        entry.put("cpu_cores_logical", Runtime.getRuntime().availableProcessors())
        physicalCores()?.let { entry.put("cpu_cores_physical", it) }
        entry.put("device_manufacturer", Build.MANUFACTURER ?: "")
        entry.put("device_model", Build.MODEL ?: "")
        entry.put("device_type", "phone")
        entry.put("is_vm", isEmulator())
        entry.put("display_screen", displayScreen(activity))
        entry.put("language", Locale.getDefault().toLanguageTag())
        return entry
    }

    private fun arch(): String = when (val abi = Build.SUPPORTED_ABIS.firstOrNull() ?: "") {
        "arm64-v8a" -> "aarch64"
        "armeabi-v7a", "armeabi" -> "arm"
        "x86_64" -> "x86_64"
        "x86" -> "x86"
        else -> abi
    }

    private fun addMemory(activity: Activity, entry: JSObject) {
        val manager = activity.getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager
            ?: return
        val info = ActivityManager.MemoryInfo()
        try {
            manager.getMemoryInfo(info)
            entry.put("memory_total_mb", info.totalMem / (1024L * 1024L))
        } catch (_: Throwable) {
            entry.put("memory_total_mb", 0L)
        }
    }

    private fun addDisk(entry: JSObject) {
        try {
            val stat = StatFs(Environment.getDataDirectory().path)
            entry.put("disk_total_gb", stat.totalBytes / (1024L * 1024L * 1024L))
            entry.put("disk_free_gb", stat.availableBytes / (1024L * 1024L * 1024L))
        } catch (_: Throwable) {
            entry.put("disk_total_gb", 0L)
            entry.put("disk_free_gb", 0L)
        }
    }

    private fun addBattery(activity: Activity, entry: JSObject) {
        val manager = activity.getSystemService(Context.BATTERY_SERVICE) as? BatteryManager
        if (manager == null) {
            entry.put("battery_present", false)
            return
        }
        entry.put("battery_present", true)
        val percent = try {
            manager.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY)
        } catch (_: Throwable) {
            -1
        }
        if (percent in 0..100) {
            entry.put("battery_percent", percent)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            try {
                entry.put("battery_charging", manager.isCharging)
            } catch (_: Throwable) {
                // 忽略：部分 ROM 不提供充电状态。
            }
        }
    }

    /**
     * 物理核数：读 /sys/devices/system/cpu（present + 每个 cpu 的 topology/core_id /
     * physical_package_id，统计不同 (package, core) 组合）。只读文件系统，不调用系统命令；
     * 不可读时返回 null（由上层如实标注未知）。
     */
    private fun physicalCores(): Int? {
        return try {
            val present = java.io.File("/sys/devices/system/cpu/present").readText().trim()
            val cpus = parseCpuList(present)
            if (cpus.isEmpty()) {
                return null
            }
            val cores = mutableSetOf<String>()
            for (cpu in cpus) {
                val base = "/sys/devices/system/cpu/cpu" + cpu + "/topology/"
                val core = java.io.File(base + "core_id").readText().trim()
                val pkg = java.io.File(base + "physical_package_id").readText().trim()
                cores.add(pkg + ":" + core)
            }
            if (cores.isEmpty()) null else cores.size
        } catch (_: Throwable) {
            null
        }
    }

    /** 解析 "0-5" / "0,2-3" 形式的 CPU 列表。 */
    private fun parseCpuList(text: String): List<Int> {
        val cpus = mutableListOf<Int>()
        for (part in text.split(',')) {
            val trimmed = part.trim()
            if (trimmed.isEmpty()) continue
            val range = trimmed.split('-')
            if (range.size == 2) {
                val start = range[0].toIntOrNull() ?: continue
                val end = range[1].toIntOrNull() ?: continue
                if (start <= end && end - start < 512) {
                    for (cpu in start..end) cpus.add(cpu)
                }
            } else {
                trimmed.toIntOrNull()?.let { cpus.add(it) }
            }
        }
        return cpus
    }

    private fun cpuModel(): String {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            val soc = try {
                Build.SOC_MODEL
            } catch (_: Throwable) {
                ""
            }
            if (!soc.isNullOrEmpty()) {
                return soc
            }
        }
        val hardware = Build.HARDWARE ?: ""
        val board = Build.BOARD ?: ""
        return if (hardware.isEmpty()) board else hardware
    }

    private fun isEmulator(): Boolean {
        val fingerprint = Build.FINGERPRINT ?: ""
        val model = Build.MODEL ?: ""
        val hardware = Build.HARDWARE ?: ""
        return fingerprint.startsWith("generic") ||
            fingerprint.contains("emulator") ||
            model.contains("sdk_gphone") ||
            model.contains("Emulator") ||
            hardware.contains("ranchu") ||
            hardware.contains("goldfish")
    }

    private fun displayScreen(activity: Activity): String {
        val metrics = activity.resources.displayMetrics
        return metrics.widthPixels.toString() + "x" + metrics.heightPixels.toString() +
            "@" + metrics.densityDpi.toString() + "dpi"
    }

    private fun localTime(): String {
        val format = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ssXXX", Locale.US)
        return format.format(Date())
    }
}
