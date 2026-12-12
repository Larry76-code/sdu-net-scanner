package cn.edu.sdu.netscanner.sensors

import android.app.Activity
import android.content.Context
import android.os.Build
import android.telephony.CellInfo
import android.telephony.CellInfoGsm
import android.telephony.CellInfoLte
import android.telephony.CellInfoWcdma
import android.telephony.TelephonyManager
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject

/**
 * CellInfo 原始数据采集（TelephonyManager.getAllCellInfo；需定位权限，部分 ROM 脱敏）。
 *
 * 仅上报原始字段（MCC/MNC/TAC/LAC/CID/PCI/RSRP 等），不做基站三角定位
 * （architecture §6.4 / D09）。AVD 无真实基带时返回空列表，报告侧标 UNVERIFIED。
 */
internal object TelephonyCollector {
    fun collect(activity: Activity): JSObject {
        val payload = JSObject()
        val cells = JSArray()
        payload.put("cells", cells)
        if (!PermissionGate.hasFineLocation(activity)) {
            payload.put("available", false)
            payload.put("reason", "denied")
            return payload
        }
        val manager = activity.getSystemService(Context.TELEPHONY_SERVICE) as? TelephonyManager
        if (manager == null) {
            payload.put("available", false)
            payload.put("reason", "no_hardware")
            return payload
        }
        val infos: List<CellInfo>? = try {
            manager.allCellInfo
        } catch (_: Throwable) {
            null
        }
        if (infos == null) {
            payload.put("available", false)
            payload.put("reason", "denied")
            return payload
        }
        for (info in infos.take(32)) {
            try {
                cells.put(cellEntry(info))
            } catch (_: Throwable) {
                // 单条 CellInfo 字段异常不影响整体。
            }
        }
        payload.put("available", true)
        return payload
    }

    private fun cellEntry(info: CellInfo): JSObject {
        val entry = JSObject()
        entry.put("registered", info.isRegistered)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q && info is android.telephony.CellInfoNr) {
            entry.put("type", "nr")
            // CellInfoNr 的 getCellIdentity()/getCellSignalStrength() 返回基类，按 NR 子类转换。
            val identity = info.cellIdentity as? android.telephony.CellIdentityNr
            val signal = info.cellSignalStrength as? android.telephony.CellSignalStrengthNr
            if (identity != null) {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    putLong(entry, "nci", try { identity.nci } catch (_: Throwable) { null })
                    putInt(entry, "arfcn", try { identity.nrarfcn } catch (_: Throwable) { null })
                }
                putInt(entry, "pci", try { identity.pci } catch (_: Throwable) { null })
                putInt(entry, "tac", try { identity.tac } catch (_: Throwable) { null })
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    fillPlmn(
                        entry,
                        try { identity.mccString } catch (_: Throwable) { null },
                        try { identity.mncString } catch (_: Throwable) { null },
                    )
                }
            }
            if (signal != null) {
                putInt(entry, "ss_rsrp", try { signal.ssRsrp } catch (_: Throwable) { null })
                putInt(entry, "ss_rsrq", try { signal.ssRsrq } catch (_: Throwable) { null })
                putInt(entry, "ss_sinr", try { signal.ssSinr } catch (_: Throwable) { null })
            }
            return entry
        }
        when (info) {
            is CellInfoLte -> {
                entry.put("type", "lte")
                val identity = info.cellIdentity
                putInt(entry, "tac", try { identity.tac } catch (_: Throwable) { null })
                putInt(entry, "cid", try { identity.ci } catch (_: Throwable) { null })
                putInt(entry, "pci", try { identity.pci } catch (_: Throwable) { null })
                putInt(entry, "arfcn", try { identity.earfcn } catch (_: Throwable) { null })
                fillPlmnSdk28(
                    entry,
                    try { identity.mccString } catch (_: Throwable) { null },
                    try { identity.mncString } catch (_: Throwable) { null },
                )
                val signal = info.cellSignalStrength
                putInt(entry, "rsrp", try { signal.rsrp } catch (_: Throwable) { null })
                putInt(entry, "rsrq", try { signal.rsrq } catch (_: Throwable) { null })
                putInt(entry, "rssnr", try { signal.rssnr } catch (_: Throwable) { null })
            }
            is CellInfoGsm -> {
                entry.put("type", "gsm")
                val identity = info.cellIdentity
                putInt(entry, "lac", try { identity.lac } catch (_: Throwable) { null })
                putInt(entry, "cid", try { identity.cid } catch (_: Throwable) { null })
                fillPlmnSdk28(
                    entry,
                    try { identity.mccString } catch (_: Throwable) { null },
                    try { identity.mncString } catch (_: Throwable) { null },
                )
                val signal = info.cellSignalStrength
                putInt(entry, "dbm", try { signal.dbm } catch (_: Throwable) { null })
            }
            is CellInfoWcdma -> {
                entry.put("type", "wcdma")
                val identity = info.cellIdentity
                putInt(entry, "lac", try { identity.lac } catch (_: Throwable) { null })
                putInt(entry, "cid", try { identity.cid } catch (_: Throwable) { null })
                putInt(entry, "psc", try { identity.psc } catch (_: Throwable) { null })
                fillPlmnSdk28(
                    entry,
                    try { identity.mccString } catch (_: Throwable) { null },
                    try { identity.mncString } catch (_: Throwable) { null },
                )
                val signal = info.cellSignalStrength
                putInt(entry, "dbm", try { signal.dbm } catch (_: Throwable) { null })
            }
            else -> entry.put("type", "unknown")
        }
        return entry
    }

    /** MCC/MNC 在 CellIdentity 子类上自 API 28 起提供。 */
    private fun fillPlmnSdk28(entry: JSObject, mcc: String?, mnc: String?) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            fillPlmn(entry, mcc, mnc)
        }
    }

    private fun fillPlmn(entry: JSObject, mcc: String?, mnc: String?) {
        putInt(entry, "mcc", mcc?.toIntOrNull())
        putInt(entry, "mnc", mnc?.toIntOrNull())
    }

    private fun putInt(entry: JSObject, key: String, value: Int?) {
        // Android 用 Integer.MAX_VALUE 表示「未知」的蜂窝信号值：如实省略，避免上报哨兵值。
        if (value != null && value != Int.MAX_VALUE) {
            entry.put(key, value)
        }
    }

    private fun putLong(entry: JSObject, key: String, value: Long?) {
        if (value != null) {
            entry.put(key, value)
        }
    }
}
