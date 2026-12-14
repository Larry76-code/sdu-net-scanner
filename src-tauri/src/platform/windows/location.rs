//! Windows 系统定位（WinRT Geolocation；权限拒绝/API 不可用返回 None，降级 manual）。

use std::future::IntoFuture;

use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use windows::Devices::Geolocation::Geolocator;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

use super::super::LocationFix;

/// 系统定位（最多阻塞数秒；调用方应放在 spawn_blocking/超时中）。
pub fn system_location() -> Option<LocationFix> {
    let handle = std::thread::Builder::new()
        .name("sdu-geolocation".to_string())
        .spawn(|| unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .ok();
            let coordinates = runtime.and_then(|runtime| {
                runtime.block_on(async {
                    let geolocator = Geolocator::new().ok()?;
                    let _ = Geolocator::RequestAccessAsync()
                        .ok()?
                        .into_future()
                        .await
                        .ok()?;
                    let position = geolocator
                        .GetGeopositionAsync()
                        .ok()?
                        .into_future()
                        .await
                        .ok()?;
                    let coordinate = position.Coordinate().ok()?;
                    let latitude = coordinate.Latitude().ok()?;
                    let longitude = coordinate.Longitude().ok()?;
                    let accuracy = coordinate.Accuracy().ok()?;
                    Some((latitude, longitude, accuracy))
                })
            });
            CoUninitialize();
            coordinates
        })
        .ok()?;
    // 定位线程最多等 8s：无传感器/无桌面会话的机器（如 CI 虚拟机）上 WinRT 调用可能长时间不返回。
    // 超时后丢弃句柄（线程分离，进程退出时由系统回收），按“定位不可用”降级。
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    while !handle.is_finished() {
        if std::time::Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let (latitude, longitude, accuracy) = handle.join().ok()??;
    if !latitude.is_finite() || !longitude.is_finite() || !(-90.0..=90.0).contains(&latitude) {
        return None;
    }
    let lat_e6 = (latitude * 1_000_000.0).round() as i64;
    let lng_e6 = (longitude * 1_000_000.0).round() as i64;
    let accuracy_dm = if accuracy.is_finite() && accuracy > 0.0 {
        Some((accuracy * 10.0).round() as u64)
    } else {
        None
    };
    Some(LocationFix {
        source: "system".to_string(),
        lat_e6,
        lng_e6,
        accuracy_dm,
        timestamp: OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn location_is_optional() {
        // 权限/定位关闭时返回 None；开启时返回契约内坐标范围。
        if let Some(fix) = super::system_location() {
            assert_eq!(fix.source, "system");
            assert!((-90_000_000..=90_000_000).contains(&fix.lat_e6));
            assert!((-180_000_000..=180_000_000).contains(&fix.lng_e6));
            assert!(!fix.timestamp.is_empty());
        }
    }
}
