//! 相机发现辅助工具：mDNS TXT 解析 + 相机 AP 热点网关回退探测
//!
//! 说明：
//! - Android (NsdManager) 与 macOS (Network.framework / NWBrowser) 各自提供系统原生 mDNS 发现能力，
//!   它们会将发现到的服务名称、IP、端口及 TXT 记录传入本模块进行统一标准化和过滤；
//! - 当手机/电脑直连相机开启的 Wi-Fi 热点且组播受限时，可直接调用 `probe_ap_gateways`
//!   快速探测尼康相机常见热点 IP (`192.168.0.1 / 1.1 / 4.1 / 100.1:15740`)。

use std::collections::HashMap;
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use crate::types::{CameraEndpoint, CameraServiceMode};

/// 尼康 PTP/IP 默认端口
pub const DEFAULT_PTPIP_PORT: u16 = 15740;

/// 尼康相机 AP 热点模式下常见的网关地址列表
pub const AP_GATEWAY_HOSTS: &[&str] = &[
    "192.168.1.1",
    "192.168.0.1",
    "192.168.4.1",
    "192.168.100.1",
];

/// mDNS 服务类型常量
pub const MDNS_SERVICE_PTP: &str = "_ptp._tcp";
pub const MDNS_SERVICE_NIKON: &str = "_nikon._tcp";

/// 根据 mDNS 发现结果与 TXT 键值构建标准化的 `CameraEndpoint`
pub fn build_mdns_endpoint(
    instance_name: String,
    host: String,
    port: u16,
    txt: &HashMap<String, String>,
) -> CameraEndpoint {
    let apps = txt.get("apps").map(|s| s.to_ascii_uppercase());
    let mode = match apps.as_deref() {
        Some(v) if v.contains("PAIR") || v.contains("NSPP") => CameraServiceMode::Pairing,
        Some(v) if v.contains("NSCC") => CameraServiceMode::ControlOrTransfer,
        _ => CameraServiceMode::Unknown,
    };

    CameraEndpoint {
        name: instance_name,
        host,
        port: if port == 0 { DEFAULT_PTPIP_PORT } else { port },
        guid: txt.get("guid").cloned(),
        vid: txt.get("vid").cloned(),
        pid: txt.get("pid").cloned(),
        mode,
        is_ap_fallback: false,
    }
}

/// 并发/快速探测尼康相机常见 AP 热点端口 (`15740`)，返回可连通的候选端点
pub fn probe_ap_gateways(timeout: Duration) -> Vec<CameraEndpoint> {
    let mut handles = Vec::with_capacity(AP_GATEWAY_HOSTS.len());

    for &host in AP_GATEWAY_HOSTS {
        handles.push(std::thread::spawn(move || {
            let addr_str = format!("{host}:{DEFAULT_PTPIP_PORT}");
            let Ok(addr) = addr_str.parse::<SocketAddr>() else {
                return None;
            };
            if TcpStream::connect_timeout(&addr, timeout).is_ok() {
                Some(CameraEndpoint {
                    name: format!("Nikon Camera AP ({host})"),
                    host: host.to_string(),
                    port: DEFAULT_PTPIP_PORT,
                    guid: None,
                    vid: None,
                    pid: None,
                    mode: CameraServiceMode::Unknown,
                    is_ap_fallback: true,
                })
            } else {
                None
            }
        }));
    }

    handles
        .into_iter()
        .filter_map(|h| h.join().ok().flatten())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nikon_mdns_txt_modes() {
        let mut txt = HashMap::new();
        txt.insert("apps".into(), "NSPP".into());
        txt.insert("guid".into(), "00112233445566778899aabbccddeeff".into());
        txt.insert("vid".into(), "04b0".into());

        let ep = build_mdns_endpoint("NIKON Z8".into(), "192.168.1.25".into(), 15740, &txt);
        assert_eq!(ep.mode, CameraServiceMode::Pairing);
        assert_eq!(ep.port, 15740);
        assert!(!ep.is_ap_fallback);

        txt.insert("apps".into(), "NSCC".into());
        let ep2 = build_mdns_endpoint("NIKON Z8".into(), "192.168.1.25".into(), 0, &txt);
        assert_eq!(ep2.mode, CameraServiceMode::ControlOrTransfer);
        assert_eq!(ep2.port, DEFAULT_PTPIP_PORT);
    }
}
