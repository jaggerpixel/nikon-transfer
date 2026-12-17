//! UniFFI 跨平台导出层（供 Android Kotlin 与 macOS Swift 直接调用）

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nikon_ptpip::{
    build_builtin_pc_dataset, build_mdns_endpoint, format_guid_hex, generate_initiator_guid,
    parse_guid_hex, parse_np3, probe_ap_gateways as core_probe_ap, CameraEndpoint, CameraInfo,
    CameraServiceMode, DownloadOptions, MediaItem, MediaKind, NikonError, NikonSession,
    PairingResult, ParsedNp3Preset, PictureControlSlotInfo, StorageVolume,
};

uniffi::setup_scaffolding!();

/// 跨端错误类型（字段命名为 `detail` 避免与 Kotlin `Throwable.message` 冲突）
#[derive(Debug, uniffi::Error)]
pub enum FfiError {
    ConnectionFailed { detail: String },
    InitRejected { reason: u32, detail: String },
    ProtocolError { detail: String },
    PtpError { opcode: u16, code: u16, detail: String },
    Cancelled,
}

impl fmt::Display for FfiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConnectionFailed { detail } => write!(f, "{detail}"),
            Self::InitRejected { detail, .. } => write!(f, "{detail}"),
            Self::ProtocolError { detail } => write!(f, "{detail}"),
            Self::PtpError { detail, .. } => write!(f, "{detail}"),
            Self::Cancelled => write!(f, "传输已取消"),
        }
    }
}

impl From<NikonError> for FfiError {
    fn from(err: NikonError) -> Self {
        match &err {
            NikonError::Io(_) => Self::ConnectionFailed {
                detail: err.to_string(),
            },
            NikonError::InitRejected { reason } => Self::InitRejected {
                reason: *reason,
                detail: err.to_string(),
            },
            NikonError::PtpResponse { opcode, code, .. } => Self::PtpError {
                opcode: *opcode,
                code: *code,
                detail: err.to_string(),
            },
            NikonError::Cancelled => Self::Cancelled,
            _ => Self::ProtocolError {
                detail: err.to_string(),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum FfiServiceMode {
    Pairing,
    ControlOrTransfer,
    Unknown,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiCameraEndpoint {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub guid: Option<String>,
    pub vid: Option<String>,
    pub pid: Option<String>,
    pub mode: FfiServiceMode,
    pub is_ap_fallback: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiCameraInfo {
    pub name: String,
    pub guid_hex: String,
    pub model: String,
    pub manufacturer: String,
    pub device_version: String,
    pub serial_number: String,
    pub supports_fast_catalog: bool,
    pub supports_partial_64: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiStorageVolume {
    pub storage_id: u32,
    pub description: String,
    pub volume_label: String,
    pub max_capacity_bytes: u64,
    pub free_space_bytes: u64,
}

#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum FfiMediaKind {
    RawNef,
    Jpeg,
    Video,
    Heif,
    Other,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiMediaItem {
    pub handle: u32,
    pub storage_id: u32,
    pub kind: FfiMediaKind,
    pub filename: String,
    pub size_bytes: u64,
    pub captured_at_unix: Option<i64>,
    pub captured_at_text: Option<String>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiPairingResult {
    pub pin_hint: Option<String>,
    pub initiator_guid_hex: String,
    pub camera_guid_hex: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiPictureControlSlot {
    pub slot_index: u8,
    pub slot_id: u32,
    pub is_empty: bool,
    pub name: String,
    pub base_id: u16,
    pub has_custom_curve: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiParsedNp3 {
    pub name: String,
    pub version: String,
    pub base_id: u16,
    pub is_flexible_color: bool,
    pub dataset: Vec<u8>,
    pub contrast: i8,
    pub brightness: i8,
    pub saturation: i8,
    pub hue: i8,
    pub sharpening: i8,
    pub clarity: i8,
    pub lut17_rgb: Vec<f32>,
    pub warnings: Vec<String>,
}

/// 解析尼康 `.NP3` 文件并生成兼容 Z7 II `0x90CD` 写入的 DataSet
#[uniffi::export]
pub fn parse_np3_preset(bytes: Vec<u8>) -> Result<FfiParsedNp3, FfiError> {
    Ok(parse_np3(&bytes)?.into())
}

/// 构造经典 36B 优化校准预设 DataSet（供内置云创风/胶片基础预设直接写机使用）
#[uniffi::export]
pub fn make_builtin_pc_dataset(
    name: String,
    base_id: u16,
    sharpening: i8,
    clarity: i8,
    contrast: i8,
    brightness: i8,
    saturation: i8,
    hue: i8,
) -> Vec<u8> {
    build_builtin_pc_dataset(&name, base_id, sharpening, clarity, contrast, brightness, saturation, hue)
}

/// 下载进度回调接口（由 Swift / Kotlin 侧实现）
#[uniffi::export(callback_interface)]
pub trait FfiTransferListener: Send + Sync {
    fn on_progress(&self, handle: u32, bytes_done: u64, total_bytes: u64);
}

/// 生成供持久化使用的 32 位十六进制客户端 GUID
#[uniffi::export]
pub fn generate_initiator_guid_hex() -> String {
    format_guid_hex(&generate_initiator_guid())
}

/// 将系统原生 mDNS 发现到的服务信息转换为标准化端点
#[uniffi::export]
pub fn parse_mdns_endpoint(
    instance_name: String,
    host: String,
    port: u16,
    txt_records: HashMap<String, String>,
) -> FfiCameraEndpoint {
    build_mdns_endpoint(instance_name, host, port, &txt_records).into()
}

/// 并发探测尼康常见热点网关 IP (`192.168.{0,1,4,100}.1:15740`)
#[uniffi::export]
pub fn probe_ap_gateways(timeout_ms: u32) -> Vec<FfiCameraEndpoint> {
    let dur = Duration::from_millis(timeout_ms.clamp(200, 10_000) as u64);
    core_probe_ap(dur).into_iter().map(Into::into).collect()
}

/// 尼康传图会话跨端客户端对象
#[derive(uniffi::Object)]
pub struct NikonTransferClient {
    session: Mutex<Option<NikonSession>>,
    cancel_flag: Arc<AtomicBool>,
    camera_name: String,
    camera_guid_hex: String,
    initiator_guid_hex: String,
}

#[uniffi::export]
impl NikonTransferClient {
    /// 建立双通道 PTP/IP 连接并开启传图会话
    #[uniffi::constructor]
    pub fn connect(
        host: String,
        port: u16,
        initiator_guid_hex: String,
        host_name: String,
        timeout_ms: u32,
    ) -> Result<Arc<Self>, FfiError> {
        let guid = if initiator_guid_hex.trim().is_empty() {
            generate_initiator_guid()
        } else {
            parse_guid_hex(&initiator_guid_hex)?
        };
        let dur = Duration::from_millis(timeout_ms.clamp(1000, 60_000) as u64);
        let session = NikonSession::connect(&host, port, guid, &host_name, dur)?;
        let camera_name = session.camera_name().to_string();
        let camera_guid_hex = session.camera_guid_hex();
        let initiator_guid_hex = session.initiator_guid_hex();

        Ok(Arc::new(Self {
            session: Mutex::new(Some(session)),
            cancel_flag: Arc::new(AtomicBool::new(false)),
            camera_name,
            camera_guid_hex,
            initiator_guid_hex,
        }))
    }

    pub fn camera_name(&self) -> String {
        self.camera_name.clone()
    }

    pub fn camera_guid_hex(&self) -> String {
        self.camera_guid_hex.clone()
    }

    pub fn initiator_guid_hex(&self) -> String {
        self.initiator_guid_hex.clone()
    }

    pub fn run_pairing(&self) -> Result<FfiPairingResult, FfiError> {
        let mut guard = self.lock_session()?;
        let res = guard.as_mut().unwrap().run_pairing()?;
        Ok(res.into())
    }

    pub fn get_device_info(&self) -> Result<FfiCameraInfo, FfiError> {
        let mut guard = self.lock_session()?;
        let info = guard.as_mut().unwrap().get_device_info()?;
        Ok(info.into())
    }

    pub fn list_storages(&self) -> Result<Vec<FfiStorageVolume>, FfiError> {
        let mut guard = self.lock_session()?;
        let list = guard.as_mut().unwrap().list_storages()?;
        Ok(list.into_iter().map(Into::into).collect())
    }

    pub fn list_media(&self, storage_id: u32) -> Result<Vec<FfiMediaItem>, FfiError> {
        let mut guard = self.lock_session()?;
        let items = guard.as_mut().unwrap().list_media(storage_id)?;
        Ok(items.into_iter().map(Into::into).collect())
    }

    pub fn get_object_info(
        &self,
        storage_id: u32,
        handle: u32,
    ) -> Result<FfiMediaItem, FfiError> {
        let mut guard = self.lock_session()?;
        let item = guard.as_mut().unwrap().get_object_info(storage_id, handle)?;
        Ok(item.into())
    }

    pub fn get_thumbnail(&self, handle: u32) -> Result<Vec<u8>, FfiError> {
        let mut guard = self.lock_session()?;
        Ok(guard.as_mut().unwrap().get_thumbnail(handle)?)
    }

    /// 获取高清晰度网格缩略图（NEF 提取 ~1620x1080 中清预览；JPG 提取 APP2 MPF 或读取原图）
    pub fn get_hd_thumbnail(
        &self,
        handle: u32,
        kind: FfiMediaKind,
        total_size_bytes: u64,
    ) -> Result<Vec<u8>, FfiError> {
        let mut guard = self.lock_session()?;
        let sz = if total_size_bytes > 0 {
            Some(total_size_bytes)
        } else {
            None
        };
        Ok(guard
            .as_mut()
            .unwrap()
            .get_hd_thumbnail(handle, kind.into(), sz)?)
    }

    /// 获取全尺寸/最高清预览图（NEF 最大内嵌 JPEG；JPG/HEIF 读取完整清晰原图）
    pub fn get_large_preview(
        &self,
        handle: u32,
        kind: FfiMediaKind,
        total_size_bytes: u64,
    ) -> Result<Vec<u8>, FfiError> {
        let mut guard = self.lock_session()?;
        let sz = if total_size_bytes > 0 {
            Some(total_size_bytes)
        } else {
            None
        };
        Ok(guard
            .as_mut()
            .unwrap()
            .get_large_preview(handle, kind.into(), sz)?)
    }

    pub fn get_nef_embedded_preview(
        &self,
        handle: u32,
        total_size_bytes: u64,
    ) -> Result<Vec<u8>, FfiError> {
        let mut guard = self.lock_session()?;
        let sz = if total_size_bytes > 0 {
            Some(total_size_bytes)
        } else {
            None
        };
        Ok(guard.as_mut().unwrap().get_nef_embedded_preview(handle, sz)?)
    }

    pub fn download_file(
        &self,
        handle: u32,
        filename_hint: String,
        dest_path: String,
        known_size_bytes: u64,
        listener: Box<dyn FfiTransferListener>,
    ) -> Result<u64, FfiError> {
        self.cancel_flag.store(false, Ordering::Relaxed);
        let mut guard = self.lock_session()?;
        let opts = DownloadOptions::default();
        let known = if known_size_bytes > 0 {
            Some(known_size_bytes)
        } else {
            None
        };
        let bytes = guard.as_mut().unwrap().download_to_file(
            handle,
            &filename_hint,
            &dest_path,
            known,
            &opts,
            Some(&self.cancel_flag),
            |p| {
                listener.on_progress(p.handle, p.bytes_done, p.total_bytes);
            },
        )?;
        Ok(bytes)
    }

    pub fn cancel_transfer(&self) {
        self.cancel_flag.store(true, Ordering::Relaxed);
    }

    pub fn list_picture_control_slots(&self) -> Result<Vec<FfiPictureControlSlot>, FfiError> {
        let mut guard = self.lock_session()?;
        let slots = guard.as_mut().unwrap().list_picture_control_slots()?;
        Ok(slots.into_iter().map(Into::into).collect())
    }

    pub fn write_picture_control_slot(
        &self,
        slot_index: u8,
        dataset: Vec<u8>,
    ) -> Result<FfiPictureControlSlot, FfiError> {
        let mut guard = self.lock_session()?;
        let updated = guard
            .as_mut()
            .unwrap()
            .write_picture_control_slot(slot_index, &dataset)?;
        Ok(updated.into())
    }

    pub fn delete_picture_control_slot(&self, slot_index: u8) -> Result<(), FfiError> {
        let mut guard = self.lock_session()?;
        guard.as_mut().unwrap().delete_picture_control_slot(slot_index)?;
        Ok(())
    }

    pub fn disconnect(&self) {
        if let Ok(mut guard) = self.session.lock() {
            if let Some(session) = guard.take() {
                let _ = session.close();
            }
        }
    }
}

impl NikonTransferClient {
    fn lock_session(&self) -> Result<std::sync::MutexGuard<'_, Option<NikonSession>>, FfiError> {
        let guard = self.session.lock().map_err(|_| FfiError::ProtocolError {
            detail: "会话锁已损坏".into(),
        })?;
        if guard.is_none() {
            return Err(FfiError::ConnectionFailed {
                detail: "相机连接已关闭".into(),
            });
        }
        Ok(guard)
    }
}

impl From<CameraEndpoint> for FfiCameraEndpoint {
    fn from(v: CameraEndpoint) -> Self {
        Self {
            name: v.name,
            host: v.host,
            port: v.port,
            guid: v.guid,
            vid: v.vid,
            pid: v.pid,
            mode: match v.mode {
                CameraServiceMode::Pairing => FfiServiceMode::Pairing,
                CameraServiceMode::ControlOrTransfer => FfiServiceMode::ControlOrTransfer,
                CameraServiceMode::Unknown => FfiServiceMode::Unknown,
            },
            is_ap_fallback: v.is_ap_fallback,
        }
    }
}

impl From<CameraInfo> for FfiCameraInfo {
    fn from(v: CameraInfo) -> Self {
        Self {
            supports_fast_catalog: v.supports_op(nikon_ptpip::opcode::NIKON_GET_MEDIA_CATALOG),
            supports_partial_64: v.supports_op(nikon_ptpip::opcode::NIKON_GET_PARTIAL_OBJECT_64),
            name: v.name,
            guid_hex: v.guid_hex,
            model: v.model,
            manufacturer: v.manufacturer,
            device_version: v.device_version,
            serial_number: v.serial_number,
        }
    }
}

impl From<StorageVolume> for FfiStorageVolume {
    fn from(v: StorageVolume) -> Self {
        Self {
            storage_id: v.storage_id,
            description: v.description,
            volume_label: v.volume_label,
            max_capacity_bytes: v.max_capacity_bytes,
            free_space_bytes: v.free_space_bytes,
        }
    }
}

impl From<MediaKind> for FfiMediaKind {
    fn from(v: MediaKind) -> Self {
        match v {
            MediaKind::RawNef => Self::RawNef,
            MediaKind::Jpeg => Self::Jpeg,
            MediaKind::Video => Self::Video,
            MediaKind::Heif => Self::Heif,
            MediaKind::Other => Self::Other,
        }
    }
}

impl From<FfiMediaKind> for MediaKind {
    fn from(v: FfiMediaKind) -> Self {
        match v {
            FfiMediaKind::RawNef => Self::RawNef,
            FfiMediaKind::Jpeg => Self::Jpeg,
            FfiMediaKind::Video => Self::Video,
            FfiMediaKind::Heif => Self::Heif,
            FfiMediaKind::Other => Self::Other,
        }
    }
}

impl From<MediaItem> for FfiMediaItem {
    fn from(v: MediaItem) -> Self {
        Self {
            handle: v.handle,
            storage_id: v.storage_id,
            kind: v.kind.into(),
            filename: v.filename,
            size_bytes: v.size_bytes,
            captured_at_unix: v.captured_at_unix,
            captured_at_text: v.captured_at_text,
        }
    }
}

impl From<PairingResult> for FfiPairingResult {
    fn from(v: PairingResult) -> Self {
        Self {
            pin_hint: v.pin_hint,
            initiator_guid_hex: v.initiator_guid_hex,
            camera_guid_hex: v.camera_guid_hex,
        }
    }
}

impl From<PictureControlSlotInfo> for FfiPictureControlSlot {
    fn from(v: PictureControlSlotInfo) -> Self {
        Self {
            slot_index: v.slot_index,
            slot_id: v.slot_id,
            is_empty: v.is_empty,
            name: v.name,
            base_id: v.base_id,
            has_custom_curve: v.has_custom_curve,
        }
    }
}

impl From<ParsedNp3Preset> for FfiParsedNp3 {
    fn from(v: ParsedNp3Preset) -> Self {
        Self {
            name: v.name,
            version: v.version,
            base_id: v.base_id,
            is_flexible_color: v.is_flexible_color,
            dataset: v.dataset,
            contrast: v.contrast,
            brightness: v.brightness,
            saturation: v.saturation,
            hue: v.hue,
            sharpening: v.sharpening,
            clarity: v.clarity,
            lut17_rgb: v.lut17_rgb,
            warnings: v.warnings,
        }
    }
}
