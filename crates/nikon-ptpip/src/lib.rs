//! 尼康无线传图核心库 (`nikon-ptpip`)

pub mod discovery;
pub mod error;
pub mod nef_preview;
pub mod picture_control;
pub mod ptpip;
pub mod session;
pub mod types;
pub mod wire;

use std::time::{SystemTime, UNIX_EPOCH};

pub use discovery::{
    build_mdns_endpoint, probe_ap_gateways, AP_GATEWAY_HOSTS, DEFAULT_PTPIP_PORT,
    MDNS_SERVICE_NIKON, MDNS_SERVICE_PTP,
};
pub use error::{ptp_code, NikonError, Result};
pub use nef_preview::{
    collect_embedded_jpegs, extract_nef_preview_on_demand, find_hd_thumbnail_embedded_jpeg,
    find_jpeg_mpf_preview, find_largest_embedded_jpeg, parse_jpeg_dimensions, EmbeddedJpegSpan,
};
pub use picture_control::{
    build_builtin_pc_dataset, parse_np3, parse_slot_dataset, ParsedNp3Preset,
    PictureControlSlotInfo, PC_SLOT_BASE, PC_SLOT_COUNT,
};
pub use ptpip::CameraEvent;
pub use session::{opcode, NikonSession};
pub use types::{
    CameraEndpoint, CameraInfo, CameraServiceMode, DownloadOptions, MediaItem, MediaKind,
    PairingResult, StorageVolume, TransferProgress,
};

/// 生成用于 PTP/IP Initiator 身份标识的 16 字节随机 UUIDv4（首次配对后应持久化保存）
pub fn generate_initiator_guid() -> [u8; 16] {
    let mut guid = [0u8; 16];
    #[cfg(unix)]
    {
        if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
            use std::io::Read;
            if f.read_exact(&mut guid).is_ok() {
                guid[6] = (guid[6] & 0x0F) | 0x40;
                guid[8] = (guid[8] & 0x3F) | 0x80;
                return guid;
            }
        }
    }

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0x517c_c1b7_2722_0a95);
    let pid = std::process::id() as u128;
    let mixed = nanos ^ (pid << 64) ^ 0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C834;
    guid.copy_from_slice(&mixed.to_le_bytes());
    guid[6] = (guid[6] & 0x0F) | 0x40;
    guid[8] = (guid[8] & 0x3F) | 0x80;
    guid
}

/// 将 32 位十六进制字符串解析为 16 字节 GUID
pub fn parse_guid_hex(hex: &str) -> Result<[u8; 16]> {
    let clean: String = hex.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    if clean.len() != 32 {
        return Err(NikonError::InvalidArgument(format!(
            "GUID 十六进制长度应为 32 个字符，实际为 {}",
            clean.len()
        )));
    }
    let mut out = [0u8; 16];
    for (i, byte) in out.iter_mut().enumerate() {
        let pair = &clean[i * 2..i * 2 + 2];
        *byte = u8::from_str_radix(pair, 16)
            .map_err(|_| NikonError::InvalidArgument(format!("非法十六进制 GUID: {hex}")))?;
    }
    Ok(out)
}

/// 将 16 字节 GUID 格式化为小写十六进制字符串
pub fn format_guid_hex(guid: &[u8; 16]) -> String {
    let mut s = String::with_capacity(32);
    for b in guid {
        s.push_str(&format!("{b:02x}"));
    }
    s
}
