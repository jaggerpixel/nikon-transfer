//! 尼康传图核心数据模型定义

/// 相机当前广播的服务模式（来源于 mDNS TXT `apps` 字段）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraServiceMode {
    /// 处于配对模式（`PAIR` / `NSPP`）
    Pairing,
    /// 处于控制/传输模式（`NSCC`）
    ControlOrTransfer,
    /// 热点网关直连或未携带 TXT 标记
    Unknown,
}

/// 发现到的尼康相机连接端点
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraEndpoint {
    /// 显示名称（mDNS 实例名或主机地址）
    pub name: String,
    /// IPv4 / 主机地址
    pub host: String,
    /// PTP/IP 端口（通常为 15740）
    pub port: u16,
    /// mDNS TXT 中的 GUID（若有）
    pub guid: Option<String>,
    /// USB/厂商 ID（TXT `vid`）
    pub vid: Option<String>,
    /// 产品 ID（TXT `pid`）
    pub pid: Option<String>,
    /// 服务模式
    pub mode: CameraServiceMode,
    /// 是否来自相机热点网关回退探测
    pub is_ap_fallback: bool,
}

/// 握手后获取到的相机基本信息
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraInfo {
    /// 相机返回的设备名称（InitCommandAck）
    pub name: String,
    /// 相机 16 字节 GUID（十六进制小写，32 字符）
    pub guid_hex: String,
    /// 设备型号（来自 GetDeviceInfo）
    pub model: String,
    /// 厂商名称
    pub manufacturer: String,
    /// 固件/设备版本
    pub device_version: String,
    /// 序列号
    pub serial_number: String,
    /// 支持的操作码列表（用于判断是否支持 0x9434 / 0x9431 / 0x9421 等尼康扩展）
    pub supported_ops: Vec<u16>,
}

impl CameraInfo {
    /// 判断相机是否支持指定 PTP 操作码
    pub fn supports_op(&self, opcode: u16) -> bool {
        self.supported_ops.contains(&opcode)
    }
}

/// 相机存储卡卷信息
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageVolume {
    /// 存储卷 ID（如 0x00010001）
    pub storage_id: u32,
    /// 存储卷描述（如卡槽 1 / XQD / CFexpress / SD）
    pub description: String,
    /// 卷标
    pub volume_label: String,
    /// 总容量（字节）
    pub max_capacity_bytes: u64,
    /// 剩余容量（字节）
    pub free_space_bytes: u64,
}

/// 媒体文件类型（匹配尼康 Handle 高位 `((handle >> 28) & 0xF)` 约定）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    /// NEF / NRW RAW 原始图像（高 4 位 = 0）
    RawNef,
    /// JPEG 图像（高 4 位 = 2）
    Jpeg,
    /// MOV / MP4 视频（高 4 位 = 5 或 6）
    Video,
    /// HEIF / HIF（部分新机型或回退 0x1008 格式判定）
    Heif,
    /// 其它格式
    Other,
}

impl MediaKind {
    /// 从尼康 0x9434 句柄高位推断媒体类型
    pub fn from_nikon_handle(handle: u32) -> Self {
        match (handle >> 28) & 0x0F {
            0 => Self::RawNef,
            2 => Self::Jpeg,
            5 | 6 => Self::Video,
            _ => Self::Other,
        }
    }

    /// 从 PTP ObjectFormat (0x1008) 推断媒体类型
    pub fn from_object_format(format: u16, filename: &str) -> Self {
        let upper = filename.to_ascii_uppercase();
        if upper.ends_with(".NEF") || upper.ends_with(".NRW") {
            return Self::RawNef;
        }
        if upper.ends_with(".JPG") || upper.ends_with(".JPEG") {
            return Self::Jpeg;
        }
        if upper.ends_with(".HIF") || upper.ends_with(".HEIF") {
            return Self::Heif;
        }
        if upper.ends_with(".MOV") || upper.ends_with(".MP4") {
            return Self::Video;
        }
        match format {
            0x3801 | 0x3800 => Self::Jpeg,
            0x300D | 0xB982 | 0x300A => Self::Video,
            0x3807 | 0xB101 | 0x3000 => Self::RawNef,
            _ => Self::Other,
        }
    }
}

/// 相机内单条媒体索引项
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaItem {
    /// PTP 对象句柄
    pub handle: u32,
    /// 所属存储卷 ID
    pub storage_id: u32,
    /// 媒体分类
    pub kind: MediaKind,
    /// 文件名（若来自 0x9434 快速目录，初始可能为空，可按需懒加载或用默认扩展名展示）
    pub filename: String,
    /// 文件大小（字节；0 表示尚未查询精确大小）
    pub size_bytes: u64,
    /// 拍摄时间（Unix 秒级时间戳，若有）
    pub captured_at_unix: Option<i64>,
    /// 格式化拍摄日期时间文本（如 `2026-12-09 16:30:00`）
    pub captured_at_text: Option<String>,
}

/// 传输进度事件
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferProgress {
    pub handle: u32,
    pub filename: String,
    pub bytes_done: u64,
    pub total_bytes: u64,
}

/// 下载选项
#[derive(Debug, Clone)]
pub struct DownloadOptions {
    /// 单次分片大小（字节，默认 1 MiB）
    pub chunk_size: usize,
    /// 若本地 `.part` 临时文件已存在，是否从已有长度断点续传
    pub resume_partial: bool,
}

impl Default for DownloadOptions {
    fn default() -> Self {
        Self {
            chunk_size: 4 * 1024 * 1024,
            resume_partial: true,
        }
    }
}

/// 配对流程反馈信息（用于 UI 展示相机屏幕上的 PIN 或确认提示）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingResult {
    /// 相机返回的配对校验码/提示文本（若有）
    pub pin_hint: Option<String>,
    /// 配对完成后应持久化的本机 Initiator GUID（16 字节十六进制）
    pub initiator_guid_hex: String,
    /// 配对完成后的相机 GUID（16 字节十六进制）
    pub camera_guid_hex: String,
}
