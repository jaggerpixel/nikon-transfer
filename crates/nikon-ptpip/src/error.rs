//! 错误类型与 PTP 响应码定义

use std::fmt;
use std::io;

/// 常用标准 PTP & 尼康厂商响应码
pub mod ptp_code {
    pub const OK: u16 = 0x2001;
    pub const GENERAL_ERROR: u16 = 0x2002;
    pub const SESSION_NOT_OPEN: u16 = 0x2003;
    pub const INVALID_TRANSACTION_ID: u16 = 0x2004;
    pub const OPERATION_NOT_SUPPORTED: u16 = 0x2005;
    pub const PARAMETER_NOT_SUPPORTED: u16 = 0x2006;
    pub const INCOMPLETE_TRANSFER: u16 = 0x2007;
    pub const INVALID_STORAGE_ID: u16 = 0x2008;
    pub const INVALID_OBJECT_HANDLE: u16 = 0x2009;
    pub const STORE_NOT_AVAILABLE: u16 = 0x2013;
    pub const DEVICE_BUSY: u16 = 0x2019;
    pub const INVALID_PARAMETER: u16 = 0x201D;
    pub const SESSION_ALREADY_OPEN: u16 = 0x201E;
    pub const ACCESS_DENIED: u16 = 0x200F;
}

/// 尼康传图统一错误类型
#[derive(Debug)]
pub enum NikonError {
    Io(io::Error),
    /// 相机在 InitFail 阶段拒绝连接（1=拒绝，2=忙线）
    InitRejected { reason: u32 },
    /// 协议数据包损坏或长度非法
    Protocol(String),
    /// 相机返回非 OK 的 PTP 响应码
    PtpResponse { opcode: u16, code: u16, detail: String },
    /// 当前文件内未找到有效的内嵌 JPEG 预览图
    NoEmbeddedPreview,
    /// 用户主动取消传输
    Cancelled,
    /// 参数错误
    InvalidArgument(String),
}

impl NikonError {
    /// 将常见 PTP 响应码转换为中文可读说明
    pub fn describe_ptp_code(code: u16) -> &'static str {
        match code {
            ptp_code::OK => "成功 (OK)",
            ptp_code::GENERAL_ERROR => "相机一般性错误 (0x2002)",
            ptp_code::SESSION_NOT_OPEN => "会话未打开或已过期 (0x2003)",
            ptp_code::INVALID_TRANSACTION_ID => "无效事务 ID (0x2004)",
            ptp_code::OPERATION_NOT_SUPPORTED => "当前相机/模式不支持该操作 (0x2005)",
            ptp_code::PARAMETER_NOT_SUPPORTED => "参数不支持 (0x2006)",
            ptp_code::INCOMPLETE_TRANSFER => "传输未完成 (0x2007)",
            ptp_code::INVALID_STORAGE_ID => "存储卡 ID 无效 (0x2008)",
            ptp_code::INVALID_OBJECT_HANDLE => "照片句柄不存在 (0x2009)",
            ptp_code::ACCESS_DENIED => "相机拒绝访问，请确认权限或切换到传输模式 (0x200F)",
            ptp_code::STORE_NOT_AVAILABLE => "存储卡不可用 (0x2013)",
            ptp_code::DEVICE_BUSY => "相机正忙，请稍后重试 (0x2019)",
            ptp_code::INVALID_PARAMETER => "相机拒绝无效参数 (0x201D)",
            ptp_code::SESSION_ALREADY_OPEN => "会话已开启 (0x201E)",
            _ => "未知 PTP 响应码",
        }
    }
}

impl fmt::Display for NikonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "网络/文件 I/O 错误: {e}"),
            Self::InitRejected { reason } => match *reason {
                1 => write!(f, "相机拒绝建立连接 (InitFail reason=1，可能需要重新配对)"),
                2 => write!(f, "相机当前正忙于其它连接 (InitFail reason=2)"),
                other => write!(f, "相机拒绝初始化连接 (InitFail reason={other})"),
            },
            Self::Protocol(msg) => write!(f, "PTP/IP 协议解析失败: {msg}"),
            Self::PtpResponse { opcode, code, detail } => write!(
                f,
                "操作 0x{opcode:04X} 返回错误 0x{code:04X} ({}) {}",
                Self::describe_ptp_code(*code),
                detail
            ),
            Self::NoEmbeddedPreview => write!(f, "未能从 RAW 文件头部解析到内嵌 JPEG 预览"),
            Self::Cancelled => write!(f, "传输已取消"),
            Self::InvalidArgument(msg) => write!(f, "参数错误: {msg}"),
        }
    }
}

impl std::error::Error for NikonError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for NikonError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

pub type Result<T> = std::result::Result<T, NikonError>;
