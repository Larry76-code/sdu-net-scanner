package cn.edu.sdu.netscanner.sensors

import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject

/** 把可空值写入 JSObject（null 时省略：Rust 侧 Option 字段缺省即 None）。 */
internal fun JSObject.putNullable(key: String, value: Any?) {
    if (value != null) {
        put(key, value)
    }
}

/** JSON 数组构建辅助。 */
internal fun jsonArrayOf(items: List<Any?>): JSArray {
    val array = JSArray()
    for (item in items) {
        array.put(item)
    }
    return array
}
