//! 尼康传图会话层：配对、模式切换、极速目录拉取、NEF 预览提取与分片断点续传

use std::fs::{self, OpenOptions};
use std::io::{BufWriter, Cursor, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::error::{ptp_code, NikonError, Result};
use crate::nef_preview::{
    extract_nef_preview_on_demand, find_jpeg_mpf_preview, EmbeddedJpegSpan,
};
use crate::picture_control::{
    parse_slot_dataset, PictureControlSlotInfo, PC_SLOT_BASE, PC_SLOT_COUNT,
};
use crate::ptpip::{CameraEvent, PtpIpTransport};
use crate::types::{
    CameraInfo, DownloadOptions, MediaItem, MediaKind, PairingResult, StorageVolume,
    TransferProgress,
};
use crate::wire::{
    decode_utf16le_z, read_ptp_string, read_ptp_u16_array, read_ptp_u32_array, read_u16_le,
    read_u32_le, read_u64_le,
};

/// 标准 PTP & 尼康厂商扩展操作码常量
pub mod opcode {
    pub const GET_DEVICE_INFO: u16 = 0x1001;
    pub const OPEN_SESSION: u16 = 0x1002;
    pub const CLOSE_SESSION: u16 = 0x1003;
    pub const GET_STORAGE_IDS: u16 = 0x1004;
    pub const GET_STORAGE_INFO: u16 = 0x1005;
    pub const GET_OBJECT_HANDLES: u16 = 0x1007;
    pub const GET_OBJECT_INFO: u16 = 0x1008;
    pub const GET_OBJECT: u16 = 0x1009;
    pub const GET_THUMB: u16 = 0x100A;
    pub const SET_DEVICE_PROP_VALUE: u16 = 0x1016;
    pub const GET_PARTIAL_OBJECT: u16 = 0x101B;

    // 尼康专有扩展操作码
    pub const NIKON_GET_PICTURE_CONTROL: u16 = 0x90CC;
    pub const NIKON_SET_PICTURE_CONTROL: u16 = 0x90CD;
    pub const NIKON_DELETE_PICTURE_CONTROL: u16 = 0x90CE;
    pub const NIKON_CONFIRM_PAIRING: u16 = 0x935A;
    pub const NIKON_GET_LARGE_OBJECT_SIZE: u16 = 0x9421;
    pub const NIKON_GET_PARTIAL_OBJECT_64: u16 = 0x9431;
    pub const NIKON_GET_MEDIA_CATALOG: u16 = 0x9434;
    pub const NIKON_SET_TRANSFER_MODE: u16 = 0x9435;
    pub const NIKON_INIT_EXT_CAPS: u16 = 0x9439;
    pub const NIKON_INITIATE_PAIRING: u16 = 0x952B;
}

/// 尼康传图会话对象（封装单台相机的连接与全套传图操作）
pub struct NikonSession {
    transport: PtpIpTransport,
    session_open: bool,
    media_mode_ready: bool,
    device_info: Option<CameraInfo>,
    supports_fast_catalog: Option<bool>,
    supports_partial_64: Option<bool>,
    supports_large_size: Option<bool>,
}

impl NikonSession {
    /// 连接相机并完成 PTP/IP 双通道握手与 OpenSession。
    ///
    /// - `initiator_guid`: 16 字节客户端 GUID（首次连接随机生成并持久化；后续重连复用同一 GUID 即可免配对）。
    /// - 若相机未配对且仅在等待配对，建议随后调用 `run_pairing()`，或当 `connect` 直接成功时即可开始传图。
    pub fn connect(
        host: &str,
        port: u16,
        initiator_guid: [u8; 16],
        host_name: &str,
        timeout: Duration,
    ) -> Result<Self> {
        let transport = PtpIpTransport::connect(host, port, initiator_guid, host_name, timeout)?;
        let mut session = Self {
            transport,
            session_open: false,
            media_mode_ready: false,
            device_info: None,
            supports_fast_catalog: None,
            supports_partial_64: None,
            supports_large_size: None,
        };
        session.open_session()?;
        // 初始化尼康扩展能力并尽量切换到传图模式（部分机型不支持 0x9439/0x9435 时容错跳过）
        session.init_nikon_extensions();
        Ok(session)
    }

    /// 返回 16 字节小写十六进制 GUID 字符串，方便持久化存储
    pub fn camera_guid_hex(&self) -> String {
        to_hex(&self.transport.camera_guid)
    }

    pub fn initiator_guid_hex(&self) -> String {
        to_hex(&self.transport.initiator_guid)
    }

    pub fn camera_name(&self) -> &str {
        &self.transport.camera_name
    }

    /// 消费后台 Event 队列（如相机新拍照片触发 `0x4002 ObjectAdded`）
    pub fn poll_events(&self) -> Vec<CameraEvent> {
        self.transport.drain_events()
    }

    /// 执行尼康 Wi-Fi 配对（`0x952B` 发起配对获取 PIN 提示 -> `0x935A([0x2001])` 等待相机端确认）
    pub fn run_pairing(&mut self) -> Result<PairingResult> {
        // 1. 发起配对 (0x952B)
        let init_tx = self
            .transport
            .transact_with_retry(opcode::NIKON_INITIATE_PAIRING, &[], None, 3)?;
        if init_tx.response_code != ptp_code::OK
            && init_tx.response_code != ptp_code::OPERATION_NOT_SUPPORTED
        {
            return Err(NikonError::PtpResponse {
                opcode: opcode::NIKON_INITIATE_PAIRING,
                code: init_tx.response_code,
                detail: "发起尼康配对失败".into(),
            });
        }

        let pin_hint = parse_pairing_pin(&init_tx.data);

        // 2. 等待用户在相机屏幕上点击 OK 确认配对（延长超时至 30s）
        let prev_timeout = Duration::from_secs(12);
        let _ = self.transport.set_timeout(Duration::from_secs(30));
        let confirm_tx = self.transport.transact_with_retry(
            opcode::NIKON_CONFIRM_PAIRING,
            &[0x2001],
            None,
            5,
        );
        let _ = self.transport.set_timeout(prev_timeout);

        let confirm_tx = confirm_tx?;
        if confirm_tx.response_code != ptp_code::OK
            && confirm_tx.response_code != ptp_code::OPERATION_NOT_SUPPORTED
        {
            return Err(NikonError::PtpResponse {
                opcode: opcode::NIKON_CONFIRM_PAIRING,
                code: confirm_tx.response_code,
                detail: "相机端未确认配对或配对超时".into(),
            });
        }

        Ok(PairingResult {
            pin_hint,
            initiator_guid_hex: self.initiator_guid_hex(),
            camera_guid_hex: self.camera_guid_hex(),
        })
    }

    /// 获取（或缓存）相机 DeviceInfo (`0x1001`)
    pub fn get_device_info(&mut self) -> Result<CameraInfo> {
        if let Some(ref cached) = self.device_info {
            return Ok(cached.clone());
        }
        let tx = self
            .transport
            .transact_with_retry(opcode::GET_DEVICE_INFO, &[], None, 3)?;
        if tx.response_code != ptp_code::OK {
            return Err(NikonError::PtpResponse {
                opcode: opcode::GET_DEVICE_INFO,
                code: tx.response_code,
                detail: String::new(),
            });
        }
        let info = parse_device_info(
            &tx.data,
            &self.transport.camera_name,
            &self.camera_guid_hex(),
        )?;
        self.device_info = Some(info.clone());
        Ok(info)
    }

    /// 确保进入媒体传图模式（`0x9435([0])`，回退 `SetDevicePropValue 0xD1F0 = 0`）
    pub fn ensure_media_mode(&mut self) -> bool {
        if self.media_mode_ready {
            return true;
        }
        if let Ok(tx) = self
            .transport
            .transact_with_retry(opcode::NIKON_SET_TRANSFER_MODE, &[0], None, 2)
        {
            if tx.response_code == ptp_code::OK {
                self.media_mode_ready = true;
                return true;
            }
        }
        // 回退设置属性 0xD1F0 = 0 (u8 单字节)
        if let Ok(tx) = self.transport.transact_with_retry(
            opcode::SET_DEVICE_PROP_VALUE,
            &[0xD1F0],
            Some(&[0u8]),
            1,
        ) {
            if tx.response_code == ptp_code::OK {
                self.media_mode_ready = true;
                return true;
            }
        }
        false
    }

    /// 列举相机内可用存储卡卷（CFexpress / XQD / SD）
    pub fn list_storages(&mut self) -> Result<Vec<StorageVolume>> {
        let ids_tx = self
            .transport
            .transact_with_retry(opcode::GET_STORAGE_IDS, &[], None, 3)?;
        if ids_tx.response_code != ptp_code::OK {
            return Err(NikonError::PtpResponse {
                opcode: opcode::GET_STORAGE_IDS,
                code: ids_tx.response_code,
                detail: String::new(),
            });
        }

        let (storage_ids, _) = read_ptp_u32_array(&ids_tx.data, 0)?;
        let mut out = Vec::with_capacity(storage_ids.len());

        for sid in storage_ids {
            if sid == 0 {
                continue;
            }
            if let Ok(vol) = self.get_storage_info(sid) {
                out.push(vol);
            }
        }
        Ok(out)
    }

    /// 列举指定存储卷中的全部照片/视频（优先使用尼康 `0x9434` 极速目录，否则回退 `0x1007` + 懒加载 `0x1008`）
    pub fn list_media(&mut self, storage_id: u32) -> Result<Vec<MediaItem>> {
        self.ensure_media_mode();

        // 1. 优先尝试尼康 0x9434 极速索引（每张照片仅 16B，上千张也可 1 次请求完成）
        if self.supports_fast_catalog != Some(false) {
            if let Ok(mut tx) = self.transport.transact_with_retry(
                opcode::NIKON_GET_MEDIA_CATALOG,
                &[storage_id, 0, 0],
                None,
                2,
            ) {
                if tx.response_code == ptp_code::ACCESS_DENIED && self.ensure_media_mode() {
                    if let Ok(retry_tx) = self.transport.transact_with_retry(
                        opcode::NIKON_GET_MEDIA_CATALOG,
                        &[storage_id, 0, 0],
                        None,
                        2,
                    ) {
                        tx = retry_tx;
                    }
                }
                if tx.response_code == ptp_code::OK {
                    if let Ok(items) = parse_0x9434_catalog(storage_id, &tx.data) {
                        self.supports_fast_catalog = Some(true);
                        return Ok(items);
                    }
                } else if matches!(
                    tx.response_code,
                    ptp_code::OPERATION_NOT_SUPPORTED | ptp_code::PARAMETER_NOT_SUPPORTED
                ) {
                    self.supports_fast_catalog = Some(false);
                }
            }
        }

        // 2. 回退标准 PTP GetObjectHandles (`0x1007`)：
        //    避免上千张照片时同步阻塞在逐张 `0x1008` 上，仅预先补全最新 24 项元信息，其余按需懒加载！
        let mut handles_tx = self.transport.transact_with_retry(
            opcode::GET_OBJECT_HANDLES,
            &[storage_id, 0, 0],
            None,
            3,
        )?;
        if handles_tx.response_code == ptp_code::ACCESS_DENIED && self.ensure_media_mode() {
            handles_tx = self.transport.transact_with_retry(
                opcode::GET_OBJECT_HANDLES,
                &[storage_id, 0, 0],
                None,
                2,
            )?;
        }
        if handles_tx.response_code != ptp_code::OK {
            return Err(NikonError::PtpResponse {
                opcode: opcode::GET_OBJECT_HANDLES,
                code: handles_tx.response_code,
                detail: String::new(),
            });
        }

        let (mut handles, _) = read_ptp_u32_array(&handles_tx.data, 0)?;
        handles.sort_unstable_by(|a, b| b.cmp(a));

        let eager_info_limit = 24usize;
        let mut items = Vec::with_capacity(handles.len());
        for (idx, handle) in handles.into_iter().enumerate() {
            if idx < eager_info_limit {
                if let Ok(item) = self.get_object_info(storage_id, handle) {
                    items.push(item);
                    continue;
                }
            }
            items.push(placeholder_media_item(storage_id, handle));
        }
        Ok(items)
    }

    /// 获取单个对象的标准元信息 (`0x1008`)，用于补齐 `0x9434` 返回项的精确文件名和大小
    pub fn get_object_info(&mut self, storage_id: u32, handle: u32) -> Result<MediaItem> {
        let mut tx =
            self.transport
                .transact_with_retry(opcode::GET_OBJECT_INFO, &[handle], None, 3)?;
        if tx.response_code == ptp_code::ACCESS_DENIED && self.ensure_media_mode() {
            tx = self
                .transport
                .transact_with_retry(opcode::GET_OBJECT_INFO, &[handle], None, 2)?;
        }
        if tx.response_code != ptp_code::OK {
            return Err(NikonError::PtpResponse {
                opcode: opcode::GET_OBJECT_INFO,
                code: tx.response_code,
                detail: String::new(),
            });
        }

        parse_object_info(storage_id, handle, &tx.data)
    }

    /// 获取文件精确字节大小（优先 `0x9421` 64位大小以支持 >4GB 视频，回退 `0x1008`）
    pub fn get_object_size(&mut self, handle: u32) -> Result<u64> {
        if self.supports_large_size != Some(false) {
            if let Ok(tx) = self.transport.transact_with_retry(
                opcode::NIKON_GET_LARGE_OBJECT_SIZE,
                &[handle],
                None,
                2,
            ) {
                if tx.response_code == ptp_code::OK && tx.data.len() >= 8 {
                    self.supports_large_size = Some(true);
                    return read_u64_le(&tx.data, 0);
                }
                if matches!(
                    tx.response_code,
                    ptp_code::OPERATION_NOT_SUPPORTED | ptp_code::PARAMETER_NOT_SUPPORTED
                ) {
                    self.supports_large_size = Some(false);
                }
            }
        }
        let info = self.get_object_info(0, handle)?;
        Ok(info.size_bytes)
    }

    /// 获取小尺寸缩略图 (`0x100A GetThumb`)，用于相册网格列表极速首屏渲染
    pub fn get_thumbnail(&mut self, handle: u32) -> Result<Vec<u8>> {
        let mut tx = self
            .transport
            .transact_with_retry(opcode::GET_THUMB, &[handle], None, 3)?;
        if tx.response_code == ptp_code::ACCESS_DENIED && self.ensure_media_mode() {
            tx = self
                .transport
                .transact_with_retry(opcode::GET_THUMB, &[handle], None, 2)?;
        }
        if tx.response_code != ptp_code::OK {
            return Err(NikonError::PtpResponse {
                opcode: opcode::GET_THUMB,
                code: tx.response_code,
                detail: String::new(),
            });
        }
        Ok(tx.data)
    }

    /// 获取适合高分屏/Retina 网格清晰展示的缩略图（严禁为缩略图下载整张原图）：
    /// - `RawNef`：提取 NEF 内嵌 ~1620x1080 中清预览 JPEG（若无中清图则回退 `0x100A`）
    /// - `Jpeg`：优先从 APP2 `MPF\0` 提取 <= 2MB 的屏幕预览；无 MPF 时立即回退 `0x100A`，绝不拖慢网格加载
    /// - `Heif`/`Video`/`Other`：直接走 `0x100A`
    pub fn get_hd_thumbnail(
        &mut self,
        handle: u32,
        kind: MediaKind,
        total_size: Option<u64>,
    ) -> Result<Vec<u8>> {
        const MAX_GRID_MPF_BYTES: u64 = 2 * 1024 * 1024;
        match kind {
            MediaKind::RawNef => self.extract_nef_jpeg(handle, total_size, true),
            MediaKind::Jpeg => {
                if let Ok(header) = self.read_partial(handle, 0, 65_536) {
                    if header.len() < 65_536 && header.starts_with(&[0xFF, 0xD8]) {
                        return Ok(header);
                    }
                    if let Some(span) = find_jpeg_mpf_preview(&header, total_size) {
                        if span.length <= MAX_GRID_MPF_BYTES {
                            if let Ok(bytes) = self.fetch_jpeg_span_with_prefix(handle, span, &header) {
                                return Ok(bytes);
                            }
                        }
                    }
                }
                self.get_thumbnail(handle)
            }
            MediaKind::Heif | MediaKind::Video | MediaKind::Other => self.get_thumbnail(handle),
        }
    }

    /// 获取供大图/100%放大镜检视的高清预览图：
    /// - `RawNef`：按需读取远端 SubIFD / MakerNote 并支持 JPEG 雕刻，提取最高像素内嵌 JPEG
    /// - `Jpeg` / `Heif`：优先单事务 `0x1009` 高速流式读取完整原图（<= 45MB），确保对焦放大锐利
    /// - `Video` / `Other`：回退 `0x100A`
    pub fn get_large_preview(
        &mut self,
        handle: u32,
        kind: MediaKind,
        total_size: Option<u64>,
    ) -> Result<Vec<u8>> {
        match kind {
            MediaKind::RawNef => self.extract_nef_jpeg(handle, total_size, false),
            MediaKind::Jpeg | MediaKind::Heif => {
                let size = total_size
                    .filter(|&s| s > 0)
                    .or_else(|| self.get_object_size(handle).ok())
                    .unwrap_or(0);
                if size > 0 && size <= 45 * 1024 * 1024 {
                    if let Ok(full) = self.get_object_bytes(handle, size as usize) {
                        if full.len() >= 1024 {
                            return Ok(full);
                        }
                    }
                    return self.read_remaining_object(handle, Vec::new(), size);
                }
                if kind == MediaKind::Jpeg {
                    return self.get_hd_thumbnail(handle, kind, total_size);
                }
                self.get_thumbnail(handle)
            }
            MediaKind::Video | MediaKind::Other => self.get_thumbnail(handle),
        }
    }

    /// 从 NEF / RAW 文件中**免全量下载**提取内嵌全尺寸 JPEG 预览图
    pub fn get_nef_embedded_preview(&mut self, handle: u32, total_size: Option<u64>) -> Result<Vec<u8>> {
        self.extract_nef_jpeg(handle, total_size, false)
    }

    fn extract_nef_jpeg(
        &mut self,
        handle: u32,
        total_size: Option<u64>,
        prefer_hd_medium: bool,
    ) -> Result<Vec<u8>> {
        self.ensure_media_mode();
        match extract_nef_preview_on_demand(total_size, prefer_hd_medium, |off, len| {
            self.read_partial(handle, off, len)
        }) {
            Ok(bytes) => Ok(bytes),
            Err(NikonError::NoEmbeddedPreview) => self.get_thumbnail(handle),
            Err(NikonError::PtpResponse {
                code: ptp_code::OPERATION_NOT_SUPPORTED | ptp_code::PARAMETER_NOT_SUPPORTED,
                ..
            }) => self.get_thumbnail(handle),
            Err(e) => Err(e),
        }
    }

    /// 单事务 `0x1009 (GetObject)` 一次性高速读取中小文件到内存（如 JPG 大图预览）
    fn get_object_bytes(&mut self, handle: u32, reserve_bytes: usize) -> Result<Vec<u8>> {
        let mut cursor = Cursor::new(Vec::with_capacity(reserve_bytes));
        let (code, _, _) =
            self.transport
                .transact_to_writer(opcode::GET_OBJECT, &[handle], &mut cursor, |_, _| Ok(()))?;
        if code != ptp_code::OK {
            return Err(NikonError::PtpResponse {
                opcode: opcode::GET_OBJECT,
                code,
                detail: String::new(),
            });
        }
        Ok(cursor.into_inner())
    }

    fn fetch_jpeg_span_with_prefix(
        &mut self,
        handle: u32,
        span: EmbeddedJpegSpan,
        prefix: &[u8],
    ) -> Result<Vec<u8>> {
        let start = span.offset as usize;
        let end = span.offset.saturating_add(span.length);
        let mut jpeg_buf = Vec::with_capacity(span.length as usize);

        // 若前缀缓存已包含全部或前段预览数据，先直接复用以减少往返
        let prefix_len = prefix.len() as u64;
        let mut cursor = span.offset;
        if span.offset < prefix_len {
            let copy_end = end.min(prefix_len) as usize;
            jpeg_buf.extend_from_slice(&prefix[start..copy_end]);
            cursor = copy_end as u64;
        }

        let chunk_step = 512 * 1024usize;
        while cursor < end {
            let want = ((end - cursor) as usize).min(chunk_step);
            let piece = self.read_partial(handle, cursor, want)?;
            if piece.is_empty() {
                break;
            }
            cursor += piece.len() as u64;
            jpeg_buf.extend_from_slice(&piece);
        }

        if jpeg_buf.len() < 2 || jpeg_buf[0] != 0xFF || jpeg_buf[1] != 0xD8 {
            return Err(NikonError::NoEmbeddedPreview);
        }
        Ok(jpeg_buf)
    }

    fn read_remaining_object(
        &mut self,
        handle: u32,
        mut buf: Vec<u8>,
        total_size: u64,
    ) -> Result<Vec<u8>> {
        let mut cursor = buf.len() as u64;
        buf.reserve((total_size.saturating_sub(cursor)) as usize);
        let chunk_step = 4 * 1024 * 1024usize;
        while cursor < total_size {
            let want = ((total_size - cursor) as usize).min(chunk_step);
            let piece = self.read_partial(handle, cursor, want)?;
            if piece.is_empty() {
                break;
            }
            cursor += piece.len() as u64;
            buf.extend_from_slice(&piece);
        }
        Ok(buf)
    }

    /// 分片读取文件区间（优先 `0x9431` 64位偏移，不支持时自动缓存并直走 `0x101B` 32位偏移）
    pub fn read_partial(&mut self, handle: u32, offset: u64, max_bytes: usize) -> Result<Vec<u8>> {
        let len_u32 = u32::try_from(max_bytes)
            .map_err(|_| NikonError::InvalidArgument("分片长度超过 u32 上限".into()))?;

        // 1. 若相机未确认不支持 0x9431，则优先使用尼康 64 位分片读取
        if self.supports_partial_64 != Some(false) {
            let off_lo = (offset & 0xFFFF_FFFF) as u32;
            let off_hi = ((offset >> 32) & 0xFFFF_FFFF) as u32;
            let tx_9431 = self.transport.transact_with_retry(
                opcode::NIKON_GET_PARTIAL_OBJECT_64,
                &[handle, off_lo, off_hi, len_u32, 0],
                None,
                2,
            )?;
            match tx_9431.response_code {
                ptp_code::OK => {
                    self.supports_partial_64 = Some(true);
                    return Ok(tx_9431.data);
                }
                ptp_code::OPERATION_NOT_SUPPORTED | ptp_code::PARAMETER_NOT_SUPPORTED => {
                    self.supports_partial_64 = Some(false);
                }
                other => {
                    return Err(NikonError::PtpResponse {
                        opcode: opcode::NIKON_GET_PARTIAL_OBJECT_64,
                        code: other,
                        detail: format!("offset={offset}, len={max_bytes}"),
                    });
                }
            }
        }

        // 2. 回退标准 0x101B（仅支持 4GB 以内偏移）
        let off_32 = u32::try_from(offset).map_err(|_| {
            NikonError::InvalidArgument("相机不支持 0x9431，无法通过 0x101B 读取超过 4GB 位置".into())
        })?;
        let tx_101b = self.transport.transact_with_retry(
            opcode::GET_PARTIAL_OBJECT,
            &[handle, off_32, len_u32],
            None,
            2,
        )?;
        if tx_101b.response_code != ptp_code::OK {
            return Err(NikonError::PtpResponse {
                opcode: opcode::GET_PARTIAL_OBJECT,
                code: tx_101b.response_code,
                detail: format!("offset={offset}, len={max_bytes}"),
            });
        }
        Ok(tx_101b.data)
    }

    /// 高速下载文件到本地路径（支持 `.part` 断点续传、取消标志与实时进度回调）
    pub fn download_to_file<P: AsRef<Path>>(
        &mut self,
        handle: u32,
        filename_hint: &str,
        dest_path: P,
        known_size: Option<u64>,
        opts: &DownloadOptions,
        cancel_flag: Option<&AtomicBool>,
        mut on_progress: impl FnMut(TransferProgress),
    ) -> Result<u64> {
        self.ensure_media_mode();

        let dest = dest_path.as_ref();
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }

        let total_size = match known_size {
            Some(sz) if sz > 0 => sz,
            _ => self.get_object_size(handle)?,
        };

        let part_path = dest.with_extension(format!(
            "{}part",
            dest.extension()
                .and_then(|e| e.to_str())
                .map(|e| format!("{e}."))
                .unwrap_or_default()
        ));

        let mut offset = 0u64;
        if opts.resume_partial && part_path.exists() {
            let existing = fs::metadata(&part_path)?.len();
            if existing > 0 && existing <= total_size {
                offset = existing;
            }
        }

        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(offset == 0)
            .open(&part_path)?;
        let mut file = file;
        if offset > 0 {
            file.seek(SeekFrom::Start(offset))?;
        }
        let mut writer = BufWriter::with_capacity(512 * 1024, file);

        // 1. 从头下载且文件 < 4 GiB 时，优先走单事务 `0x1009 (GetObject)` 零停顿流式传输（最快！）
        if offset == 0 && total_size < 4 * 1024 * 1024 * 1024 {
            let (code, _, written) = self.transport.transact_to_writer(
                opcode::GET_OBJECT,
                &[handle],
                &mut writer,
                |done, expected| {
                    if cancel_flag.is_some_and(|c| c.load(Ordering::Relaxed)) {
                        return Err(NikonError::Cancelled);
                    }
                    on_progress(TransferProgress {
                        handle,
                        filename: filename_hint.to_string(),
                        bytes_done: done,
                        total_bytes: expected.unwrap_or(total_size).max(done),
                    });
                    Ok(())
                },
            )?;

            if code == ptp_code::OK && (total_size == 0 || written >= total_size) && written > 0 {
                writer.flush()?;
                drop(writer);
                fs::rename(&part_path, dest)?;
                return Ok(written);
            }

            if written == 0 && code != ptp_code::OK && total_size == 0 {
                return Err(NikonError::PtpResponse {
                    opcode: opcode::GET_OBJECT,
                    code,
                    detail: String::new(),
                });
            }

            // 若相机仅返回部分数据或拒绝 0x1009，从已落盘字节起自动接续走大分片 0x9431
            writer.flush()?;
            offset = written;
        }

        // 2. 断点续传、>4GB 视频或 0x1009 回退路径：4 MiB 大分片连续拉取
        let chunk_size = opts.chunk_size.max(256 * 1024);
        while offset < total_size {
            if cancel_flag.is_some_and(|c| c.load(Ordering::Relaxed)) {
                let _ = writer.flush();
                return Err(NikonError::Cancelled);
            }

            let want = ((total_size - offset) as usize).min(chunk_size);
            let piece = self.read_partial(handle, offset, want)?;
            if piece.is_empty() {
                return Err(NikonError::Protocol(format!(
                    "下载提前结束: handle=0x{handle:08X}, offset={offset}, total={total_size}"
                )));
            }
            writer.write_all(&piece)?;
            offset += piece.len() as u64;

            on_progress(TransferProgress {
                handle,
                filename: filename_hint.to_string(),
                bytes_done: offset,
                total_bytes: total_size,
            });
        }

        writer.flush()?;
        drop(writer);
        fs::rename(&part_path, dest)?;
        Ok(offset)
    }

    /// 读取相机机身自定义优化校准 C1–C9 全部槽位 (`0x90CC`, slot_id 201..=209)
    pub fn list_picture_control_slots(&mut self) -> Result<Vec<PictureControlSlotInfo>> {
        if self.media_mode_ready {
            let _ = self.ensure_control_mode();
        }
        let mut slots = Vec::with_capacity(PC_SLOT_COUNT as usize);
        for idx in 1..=PC_SLOT_COUNT {
            let slot_id = PC_SLOT_BASE + (idx as u32) - 1;
            let info = match self.read_picture_control_slot(idx, slot_id) {
                Ok(s) => s,
                Err(NikonError::PtpResponse { code, .. }) => PictureControlSlotInfo {
                    slot_index: idx,
                    slot_id,
                    is_empty: true,
                    name: format!("读取失败 (0x{code:04X})"),
                    base_id: 0,
                    has_custom_curve: false,
                },
                Err(e) => return Err(e),
            };
            slots.push(info);
        }
        Ok(slots)
    }

    /// 向机身指定 C1–C9 槽位写入兼容优化校准 DataSet (`0x90CD`)，写完回读校验
    pub fn write_picture_control_slot(
        &mut self,
        slot_index: u8,
        dataset: &[u8],
    ) -> Result<PictureControlSlotInfo> {
        if !(1..=PC_SLOT_COUNT).contains(&slot_index) {
            return Err(NikonError::InvalidArgument("只能选择 C1–C9 自定义槽位".into()));
        }
        if dataset.len() != 36 && dataset.len() != 614 {
            return Err(NikonError::InvalidArgument(format!(
                "优化校准 DataSet 长度应为 36 或 614 字节，实际为 {}",
                dataset.len()
            )));
        }
        if self.media_mode_ready {
            let _ = self.ensure_control_mode();
        }
        let slot_id = PC_SLOT_BASE + (slot_index as u32) - 1;
        let mut tx = self.transport.transact_with_retry(
            opcode::NIKON_SET_PICTURE_CONTROL,
            &[slot_id, 0],
            Some(dataset),
            5,
        )?;
        if tx.response_code != ptp_code::OK
            && tx.response_code != ptp_code::INVALID_PARAMETER
            && self.ensure_control_mode()
        {
            std::thread::sleep(Duration::from_millis(120));
            tx = self.transport.transact_with_retry(
                opcode::NIKON_SET_PICTURE_CONTROL,
                &[slot_id, 0],
                Some(dataset),
                5,
            )?;
        }
        if tx.response_code != ptp_code::OK {
            return Err(NikonError::PtpResponse {
                opcode: opcode::NIKON_SET_PICTURE_CONTROL,
                code: tx.response_code,
                detail: format!("写入槽位 C{slot_index} 失败"),
            });
        }
        // 给机身 NVRAM 留出短暂落盘时间再回读校验
        std::thread::sleep(Duration::from_millis(120));
        self.read_picture_control_slot(slot_index, slot_id)
    }

    /// 清除相机指定 C1–C9 自定义优化校准槽位 (`0x90CE`)
    pub fn delete_picture_control_slot(&mut self, slot_index: u8) -> Result<()> {
        if !(1..=PC_SLOT_COUNT).contains(&slot_index) {
            return Err(NikonError::InvalidArgument("只能选择 C1–C9 自定义槽位".into()));
        }
        if self.media_mode_ready {
            let _ = self.ensure_control_mode();
        }
        let slot_id = PC_SLOT_BASE + (slot_index as u32) - 1;
        let mut tx = self.transport.transact_with_retry(
            opcode::NIKON_DELETE_PICTURE_CONTROL,
            &[slot_id],
            None,
            5,
        )?;
        if tx.response_code != ptp_code::OK && self.ensure_control_mode() {
            std::thread::sleep(Duration::from_millis(120));
            tx = self.transport.transact_with_retry(
                opcode::NIKON_DELETE_PICTURE_CONTROL,
                &[slot_id],
                None,
                5,
            )?;
        }
        if tx.response_code != ptp_code::OK {
            return Err(NikonError::PtpResponse {
                opcode: opcode::NIKON_DELETE_PICTURE_CONTROL,
                code: tx.response_code,
                detail: format!("清空槽位 C{slot_index} 失败"),
            });
        }
        Ok(())
    }

    fn read_picture_control_slot(
        &mut self,
        slot_index: u8,
        slot_id: u32,
    ) -> Result<PictureControlSlotInfo> {
        let mut tx = self.transport.transact_with_retry(
            opcode::NIKON_GET_PICTURE_CONTROL,
            &[slot_id, 0],
            None,
            5,
        )?;
        if tx.response_code != ptp_code::OK && self.ensure_control_mode() {
            std::thread::sleep(Duration::from_millis(120));
            tx = self.transport.transact_with_retry(
                opcode::NIKON_GET_PICTURE_CONTROL,
                &[slot_id, 0],
                None,
                5,
            )?;
        }
        if tx.response_code != ptp_code::OK {
            return Err(NikonError::PtpResponse {
                opcode: opcode::NIKON_GET_PICTURE_CONTROL,
                code: tx.response_code,
                detail: format!("读取槽位 C{slot_index} 失败"),
            });
        }
        parse_slot_dataset(slot_index, slot_id, &tx.data)
    }

    /// 切换到应用控制模式 (`0x9435(1)` / `0xD1F0=1`)，供写入 C1–C9 优化校准时使用
    pub fn ensure_control_mode(&mut self) -> bool {
        if let Ok(tx) = self
            .transport
            .transact_with_retry(opcode::NIKON_SET_TRANSFER_MODE, &[1], None, 2)
        {
            if tx.response_code == ptp_code::OK {
                self.media_mode_ready = false;
                return true;
            }
        }
        if let Ok(tx) = self.transport.transact_with_retry(
            opcode::SET_DEVICE_PROP_VALUE,
            &[0xD1F0],
            Some(&[1u8]),
            1,
        ) {
            if tx.response_code == ptp_code::OK {
                self.media_mode_ready = false;
                return true;
            }
        }
        false
    }

    /// 主动关闭会话（`0x1003`）
    pub fn close(mut self) -> Result<()> {
        if self.session_open {
            let _ = self
                .transport
                .transact_with_retry(opcode::CLOSE_SESSION, &[], None, 1);
            self.session_open = false;
        }
        Ok(())
    }

    fn open_session(&mut self) -> Result<()> {
        let tx = self
            .transport
            .transact_with_retry(opcode::OPEN_SESSION, &[1], None, 3)?;
        match tx.response_code {
            ptp_code::OK | ptp_code::SESSION_ALREADY_OPEN => {
                self.session_open = true;
                Ok(())
            }
            code => Err(NikonError::PtpResponse {
                opcode: opcode::OPEN_SESSION,
                code,
                detail: "打开 PTP 会话失败".into(),
            }),
        }
    }

    fn init_nikon_extensions(&mut self) {
        let _ = self
            .transport
            .transact_with_retry(opcode::NIKON_INIT_EXT_CAPS, &[9], None, 1);
        let _ = self
            .transport
            .transact_with_retry(opcode::NIKON_INIT_EXT_CAPS, &[13], None, 1);
    }

    fn get_storage_info(&mut self, storage_id: u32) -> Result<StorageVolume> {
        let mut tx =
            self.transport
                .transact_with_retry(opcode::GET_STORAGE_INFO, &[storage_id], None, 2)?;
        if matches!(
            tx.response_code,
            ptp_code::INVALID_STORAGE_ID | ptp_code::STORE_NOT_AVAILABLE
        ) && (storage_id & 1) == 0
        {
            tx = self.transport.transact_with_retry(
                opcode::GET_STORAGE_INFO,
                &[storage_id | 1],
                None,
                2,
            )?;
        }

        if tx.response_code != ptp_code::OK {
            return Err(NikonError::PtpResponse {
                opcode: opcode::GET_STORAGE_INFO,
                code: tx.response_code,
                detail: String::new(),
            });
        }

        parse_storage_info(storage_id, &tx.data)
    }
}

impl Drop for NikonSession {
    fn drop(&mut self) {
        if self.session_open {
            let _ = self
                .transport
                .transact_with_retry(opcode::CLOSE_SESSION, &[], None, 0);
            self.session_open = false;
        }
    }
}

/// 解析 `0x952B` 返回的配对提示（可能为 ASCII 数字字符串或 UTF-16LE PIN）
fn parse_pairing_pin(data: &[u8]) -> Option<String> {
    if data.is_empty() {
        return None;
    }
    if data.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'-' || *b == 0) {
        let s = String::from_utf8_lossy(data)
            .trim_end_matches('\0')
            .trim()
            .to_string();
        if !s.is_empty() {
            return Some(s);
        }
    }
    let utf16 = decode_utf16le_z(data).trim().to_string();
    if !utf16.is_empty() {
        Some(utf16)
    } else {
        None
    }
}

/// 解析标准 PTP DeviceInfo (`0x1001`) 数据包
pub fn parse_device_info(data: &[u8], ack_name: &str, guid_hex: &str) -> Result<CameraInfo> {
    if data.len() < 12 {
        return Err(NikonError::Protocol("DeviceInfo 长度不足".into()));
    }
    let mut pos = 8; // 跳过 StandardVersion(2) + VendorExtID(4) + VendorExtVersion(2)
    let (_vendor_desc, next) = read_ptp_string(data, pos)?;
    pos = next + 2; // 跳过 FunctionalMode(2)
    let (supported_ops, next) = read_ptp_u16_array(data, pos)?;
    pos = next;
    let (_events, next) = read_ptp_u16_array(data, pos)?;
    pos = next;
    let (_props, next) = read_ptp_u16_array(data, pos)?;
    pos = next;
    let (_cap_formats, next) = read_ptp_u16_array(data, pos)?;
    pos = next;
    let (_img_formats, next) = read_ptp_u16_array(data, pos)?;
    pos = next;

    let (manufacturer, next) = read_ptp_string(data, pos)?;
    let (model, next) = read_ptp_string(data, next)?;
    let (device_version, next) = read_ptp_string(data, next)?;
    let (serial_number, _) = read_ptp_string(data, next)?;

    Ok(CameraInfo {
        name: if ack_name.is_empty() {
            model.clone()
        } else {
            ack_name.to_string()
        },
        guid_hex: guid_hex.to_string(),
        model,
        manufacturer,
        device_version,
        serial_number,
        supported_ops,
    })
}

/// 解析标准 PTP StorageInfo (`0x1005`) 数据包
pub fn parse_storage_info(storage_id: u32, data: &[u8]) -> Result<StorageVolume> {
    if data.len() < 26 {
        return Err(NikonError::Protocol(format!(
            "StorageInfo 长度过短: {}",
            data.len()
        )));
    }
    let max_capacity_bytes = read_u64_le(data, 6)?;
    let free_space_bytes = read_u64_le(data, 14)?;
    let (description, next) = read_ptp_string(data, 26)?;
    let (volume_label, _) = if next < data.len() {
        read_ptp_string(data, next).unwrap_or_default()
    } else {
        (String::new(), next)
    };

    Ok(StorageVolume {
        storage_id,
        description: if description.is_empty() {
            format!("卡槽 0x{storage_id:08X}")
        } else {
            description
        },
        volume_label,
        max_capacity_bytes,
        free_space_bytes,
    })
}

/// 解析尼康 `0x9434` 极速目录数据包：`[u32 version=100][u32 count] + count * 16B`
pub fn parse_0x9434_catalog(storage_id: u32, data: &[u8]) -> Result<Vec<MediaItem>> {
    if data.len() < 8 {
        return Err(NikonError::Protocol("0x9434 目录头部不足 8 字节".into()));
    }
    let version = read_u32_le(data, 0)?;
    if version != 100 {
        return Err(NikonError::Protocol(format!(
            "不支持的 0x9434 目录版本: {version}"
        )));
    }
    let count = read_u32_le(data, 4)? as usize;
    let expected_len = 8usize
        .checked_add(count.saturating_mul(16))
        .ok_or_else(|| NikonError::Protocol("0x9434 条目数溢出".into()))?;
    if data.len() < expected_len {
        return Err(NikonError::Protocol(format!(
            "0x9434 目录长度异常: got={}, expected>={expected_len}",
            data.len()
        )));
    }

    let mut items = Vec::with_capacity(count);
    for idx in 0..count {
        let base = 8 + idx * 16;
        let handle = read_u32_le(data, base)?;
        let sec = data[base + 9];
        let min = data[base + 10];
        let hour = data[base + 11];
        let day = data[base + 12];
        let month = data[base + 13];
        let year = read_u16_le(data, base + 14)?;

        let (captured_at_unix, captured_at_text) =
            if (1970..10000).contains(&year) && (1..=12).contains(&month) && (1..=31).contains(&day)
            {
                let unix = civil_datetime_to_unix(year as i64, month, day, hour, min, sec);
                let text = format!("{year:04}-{month:02}-{day:02} {hour:02}:{min:02}:{sec:02}");
                (Some(unix), Some(text))
            } else {
                (None, None)
            };

        let item = placeholder_media_item(storage_id, handle);
        items.push(MediaItem {
            captured_at_unix,
            captured_at_text,
            ..item
        });
    }
    Ok(items)
}

fn placeholder_media_item(storage_id: u32, handle: u32) -> MediaItem {
    let kind = MediaKind::from_nikon_handle(handle);
    let ext = match kind {
        MediaKind::RawNef => "NEF",
        MediaKind::Jpeg => "JPG",
        MediaKind::Video => "MOV",
        MediaKind::Heif => "HIF",
        MediaKind::Other => "BIN",
    };
    let filename = format!("DSC_{:04X}.{ext}", handle & 0xFFFF);
    MediaItem {
        handle,
        storage_id,
        kind,
        filename,
        size_bytes: 0,
        captured_at_unix: None,
        captured_at_text: None,
    }
}

/// 解析标准 PTP ObjectInfo (`0x1008`) 数据包
pub fn parse_object_info(storage_id: u32, handle: u32, data: &[u8]) -> Result<MediaItem> {
    if data.len() < 52 {
        return Err(NikonError::Protocol("ObjectInfo 长度不足 52 字节".into()));
    }
    let resolved_storage = read_u32_le(data, 0)?;
    let object_format = read_u16_le(data, 4)?;
    let size_bytes = read_u32_le(data, 8)? as u64;
    let (filename, next) = read_ptp_string(data, 52)?;
    let (capture_raw, _) = if next < data.len() {
        read_ptp_string(data, next).unwrap_or_default()
    } else {
        (String::new(), next)
    };

    let (captured_at_unix, captured_at_text) = parse_ptp_datetime(&capture_raw);
    let kind = MediaKind::from_object_format(object_format, &filename);

    Ok(MediaItem {
        handle,
        storage_id: if storage_id == 0 {
            resolved_storage
        } else {
            storage_id
        },
        kind,
        filename,
        size_bytes,
        captured_at_unix,
        captured_at_text,
    })
}

/// 解析 PTP 标准时间字符串 `YYYYMMDDTHHMMSS`
fn parse_ptp_datetime(s: &str) -> (Option<i64>, Option<String>) {
    let trimmed = s.trim();
    if trimmed.len() < 15 || !trimmed.as_bytes().get(8).is_some_and(|c| *c == b'T') {
        return (None, None);
    }
    let Ok(year) = trimmed[0..4].parse::<i64>() else {
        return (None, None);
    };
    let Ok(month) = trimmed[4..6].parse::<u8>() else {
        return (None, None);
    };
    let Ok(day) = trimmed[6..8].parse::<u8>() else {
        return (None, None);
    };
    let Ok(hour) = trimmed[9..11].parse::<u8>() else {
        return (None, None);
    };
    let Ok(min) = trimmed[11..13].parse::<u8>() else {
        return (None, None);
    };
    let Ok(sec) = trimmed[13..15].parse::<u8>() else {
        return (None, None);
    };
    let unix = civil_datetime_to_unix(year, month, day, hour, min, sec);
    let text = format!("{year:04}-{month:02}-{day:02} {hour:02}:{min:02}:{sec:02}");
    (Some(unix), Some(text))
}

/// 无外部日期库依赖的公历转 Unix 秒时间戳（Howard Hinnant 算法）
fn civil_datetime_to_unix(year: i64, month: u8, day: u8, hour: u8, min: u8, sec: u8) -> i64 {
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = month as i64;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + (day as i64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    days * 86_400 + (hour as i64) * 3600 + (min as i64) * 60 + (sec as i64)
}

fn to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_0x9434_catalog_entries() {
        let mut buf = Vec::new();
        buf.extend_from_slice(&100u32.to_le_bytes()); // version = 100
        buf.extend_from_slice(&2u32.to_le_bytes()); // count = 2

        // Entry 0: NEF handle (高4位=0), 2026-12-09 16:30:05
        let mut e0 = [0u8; 16];
        e0[0..4].copy_from_slice(&0x0100_0001u32.to_le_bytes());
        e0[9] = 5;
        e0[10] = 30;
        e0[11] = 16;
        e0[12] = 9;
        e0[13] = 12;
        e0[14..16].copy_from_slice(&2026u16.to_le_bytes());
        buf.extend_from_slice(&e0);

        // Entry 1: JPG handle (高4位=2), 2026-12-09 16:31:00
        let mut e1 = [0u8; 16];
        e1[0..4].copy_from_slice(&0x2100_0002u32.to_le_bytes());
        e1[9] = 0;
        e1[10] = 31;
        e1[11] = 16;
        e1[12] = 9;
        e1[13] = 12;
        e1[14..16].copy_from_slice(&2026u16.to_le_bytes());
        buf.extend_from_slice(&e1);

        let items = parse_0x9434_catalog(0x0001_0001, &buf).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].kind, MediaKind::RawNef);
        assert_eq!(
            items[0].captured_at_text.as_deref(),
            Some("2026-12-09 16:30:05")
        );
        assert_eq!(items[1].kind, MediaKind::Jpeg);
    }

    #[test]
    fn parses_0x9434_catalog_with_trailing_padding() {
        let mut buf = Vec::new();
        buf.extend_from_slice(&100u32.to_le_bytes());
        buf.extend_from_slice(&1u32.to_le_bytes());
        let mut e0 = [0u8; 16];
        e0[0..4].copy_from_slice(&0x2100_0007u32.to_le_bytes());
        e0[9] = 1;
        e0[10] = 2;
        e0[11] = 3;
        e0[12] = 17;
        e0[13] = 12;
        e0[14..16].copy_from_slice(&2026u16.to_le_bytes());
        buf.extend_from_slice(&e0);
        buf.extend_from_slice(&[0u8; 8]);

        let items = parse_0x9434_catalog(0x0001_0001, &buf).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, MediaKind::Jpeg);
    }
}
