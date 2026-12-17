//! PTP/IP 帧编解码与标准 PTP 二进制数据读取工具

use std::io::{Read, Write};

use crate::error::{NikonError, Result};

/// PTP/IP 控制/事件帧类型（ISO 15740）
pub mod packet_type {
    pub const INIT_COMMAND_REQ: u32 = 1;
    pub const INIT_COMMAND_ACK: u32 = 2;
    pub const INIT_EVENT_REQ: u32 = 3;
    pub const INIT_EVENT_ACK: u32 = 4;
    pub const INIT_FAIL: u32 = 5;
    pub const CMD_REQ: u32 = 6;
    pub const CMD_RESP: u32 = 7;
    pub const EVENT: u32 = 8;
    pub const START_DATA: u32 = 9;
    pub const DATA: u32 = 10;
    pub const CANCEL: u32 = 11;
    pub const END_DATA: u32 = 12;
}

/// 单个 PTP/IP 帧的最大允许体积（128 MiB 保护阈值，防止异常数据包 OOM）
pub const MAX_FRAME_LEN: usize = 128 * 1024 * 1024;

/// 默认 PTP/IP 协议版本号（v1.0）
pub const PTPIP_PROTOCOL_VERSION: u32 = 0x0001_0000;

/// 解码后的原始 PTP/IP 帧
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PtpIpFrame {
    pub packet_type: u32,
    pub payload: Vec<u8>,
}

/// 向流写入一个完整的 PTP/IP 帧：`[u32 total_len][u32 packet_type][payload]`
pub fn write_frame<W: Write>(writer: &mut W, packet_type: u32, payload: &[u8]) -> Result<()> {
    let total_len = 8usize
        .checked_add(payload.len())
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| NikonError::Protocol("PTP/IP 帧长度溢出".into()))?;

    let mut header = [0u8; 8];
    header[0..4].copy_from_slice(&total_len.to_le_bytes());
    header[4..8].copy_from_slice(&packet_type.to_le_bytes());
    writer.write_all(&header)?;
    if !payload.is_empty() {
        writer.write_all(payload)?;
    }
    writer.flush()?;
    Ok(())
}

/// 读取 8 字节 PTP/IP 帧头，返回 `(packet_type, payload_len)`
#[inline]
pub fn read_frame_header<R: Read>(reader: &mut R) -> Result<(u32, usize)> {
    let mut header = [0u8; 8];
    reader.read_exact(&mut header)?;
    let total_len = u32::from_le_bytes(header[0..4].try_into().unwrap()) as usize;
    let packet_type = u32::from_le_bytes(header[4..8].try_into().unwrap());

    if total_len < 8 || total_len > MAX_FRAME_LEN {
        return Err(NikonError::Protocol(format!(
            "非法 PTP/IP 帧长度 total_len={total_len}, type={packet_type}"
        )));
    }
    Ok((packet_type, total_len - 8))
}

/// 复用外部缓冲区从流读取一帧（减少高频分片下载时的堆内存分配），返回 `packet_type`
pub fn read_frame_into<R: Read>(reader: &mut R, buf: &mut Vec<u8>) -> Result<u32> {
    let (packet_type, payload_len) = read_frame_header(reader)?;
    buf.resize(payload_len, 0);
    if payload_len > 0 {
        reader.read_exact(buf)?;
    }
    Ok(packet_type)
}

/// 从流读取一个完整的 PTP/IP 帧
pub fn read_frame<R: Read>(reader: &mut R) -> Result<PtpIpFrame> {
    let mut payload = Vec::new();
    let packet_type = read_frame_into(reader, &mut payload)?;
    Ok(PtpIpFrame {
        packet_type,
        payload,
    })
}

/// 编码 `InitCommandRequest` 载荷：`16B GUID + UTF-16LE(\\0) 主机名 + u32 版本`
pub fn encode_init_command_req(initiator_guid: &[u8; 16], host_name: &str) -> Vec<u8> {
    let utf16 = encode_utf16le_z(host_name);
    let mut buf = Vec::with_capacity(16 + utf16.len() + 4);
    buf.extend_from_slice(initiator_guid);
    buf.extend_from_slice(&utf16);
    buf.extend_from_slice(&PTPIP_PROTOCOL_VERSION.to_le_bytes());
    buf
}

/// 解码 `InitCommandAck` 载荷
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitCommandAck {
    pub connection_number: u32,
    pub camera_guid: [u8; 16],
    pub camera_name: String,
    pub protocol_version: u32,
}

pub fn decode_init_command_ack(payload: &[u8]) -> Result<InitCommandAck> {
    if payload.len() < 24 {
        return Err(NikonError::Protocol(format!(
            "InitCommandAck 长度过短: {}",
            payload.len()
        )));
    }
    let connection_number = read_u32_le(payload, 0)?;
    let mut camera_guid = [0u8; 16];
    camera_guid.copy_from_slice(&payload[4..20]);

    let version_offset = payload.len().saturating_sub(4);
    let name_bytes = &payload[20..version_offset];
    let camera_name = decode_utf16le_z(name_bytes);
    let protocol_version = if version_offset >= 20 && payload.len() >= 24 {
        read_u32_le(payload, version_offset)?
    } else {
        PTPIP_PROTOCOL_VERSION
    };

    Ok(InitCommandAck {
        connection_number,
        camera_guid,
        camera_name,
        protocol_version,
    })
}

/// 编码 `CmdRequest` 载荷：`u32 data_phase + u16 opcode + u32 tx_id + u32[] params`
pub fn encode_cmd_req(data_phase: u32, opcode: u16, tx_id: u32, params: &[u32]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(10 + params.len() * 4);
    buf.extend_from_slice(&data_phase.to_le_bytes());
    buf.extend_from_slice(&opcode.to_le_bytes());
    buf.extend_from_slice(&tx_id.to_le_bytes());
    for &p in params {
        buf.extend_from_slice(&p.to_le_bytes());
    }
    buf
}

/// 解码 `CmdResponse` 载荷
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CmdResp {
    pub response_code: u16,
    pub tx_id: u32,
    pub params: Vec<u32>,
}

pub fn decode_cmd_resp(payload: &[u8]) -> Result<CmdResp> {
    if payload.len() < 6 {
        return Err(NikonError::Protocol(format!(
            "CmdResp 长度过短: {}",
            payload.len()
        )));
    }
    let response_code = read_u16_le(payload, 0)?;
    let tx_id = read_u32_le(payload, 2)?;
    let mut params = Vec::new();
    let mut offset = 6;
    while offset + 4 <= payload.len() {
        params.push(read_u32_le(payload, offset)?);
        offset += 4;
    }
    Ok(CmdResp {
        response_code,
        tx_id,
        params,
    })
}

/// 将字符串编码为带 `\0` 结尾的 UTF-16LE 字节流
pub fn encode_utf16le_z(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity((s.len() + 1) * 2);
    for unit in s.encode_utf16() {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// 解码带 `\0` 结尾（或截断）的 UTF-16LE 字节流
pub fn decode_utf16le_z(bytes: &[u8]) -> String {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.chunks_exact(2) {
        let u = u16::from_le_bytes([chunk[0], chunk[1]]);
        if u == 0 {
            break;
        }
        units.push(u);
    }
    String::from_utf16_lossy(&units)
}

/// 读取标准 PTP 字符串（`[u8 char_count][char_count * u16_le]`），返回 `(文本, 下一偏移)`
pub fn read_ptp_string(buf: &[u8], offset: usize) -> Result<(String, usize)> {
    let count = *buf
        .get(offset)
        .ok_or_else(|| NikonError::Protocol("读取 PTP 字符串长度越界".into()))? as usize;
    let start = offset + 1;
    let byte_len = count
        .checked_mul(2)
        .ok_or_else(|| NikonError::Protocol("PTP 字符串长度溢出".into()))?;
    let end = start
        .checked_add(byte_len)
        .ok_or_else(|| NikonError::Protocol("PTP 字符串偏移溢出".into()))?;
    if end > buf.len() {
        return Err(NikonError::Protocol(format!(
            "PTP 字符串越界: need={end}, len={}",
            buf.len()
        )));
    }
    let s = decode_utf16le_z(&buf[start..end]);
    Ok((s, end))
}

/// 读取标准 PTP `u16` 数组（`[u32 count][count * u16_le]`），返回 `(Vec<u16>, 下一偏移)`
pub fn read_ptp_u16_array(buf: &[u8], offset: usize) -> Result<(Vec<u16>, usize)> {
    let count = read_u32_le(buf, offset)? as usize;
    let mut pos = offset + 4;
    let need = pos
        .checked_add(count.saturating_mul(2))
        .ok_or_else(|| NikonError::Protocol("PTP u16 数组长度溢出".into()))?;
    if need > buf.len() {
        return Err(NikonError::Protocol(format!(
            "PTP u16 数组越界: need={need}, len={}",
            buf.len()
        )));
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        out.push(read_u16_le(buf, pos)?);
        pos += 2;
    }
    Ok((out, pos))
}

/// 读取标准 PTP `u32` 数组（`[u32 count][count * u32_le]`），返回 `(Vec<u32>, 下一偏移)`
pub fn read_ptp_u32_array(buf: &[u8], offset: usize) -> Result<(Vec<u32>, usize)> {
    let count = read_u32_le(buf, offset)? as usize;
    let mut pos = offset + 4;
    let need = pos
        .checked_add(count.saturating_mul(4))
        .ok_or_else(|| NikonError::Protocol("PTP u32 数组长度溢出".into()))?;
    if need > buf.len() {
        return Err(NikonError::Protocol(format!(
            "PTP u32 数组越界: need={need}, len={}",
            buf.len()
        )));
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        out.push(read_u32_le(buf, pos)?);
        pos += 4;
    }
    Ok((out, pos))
}

#[inline]
pub fn read_u16_le(buf: &[u8], offset: usize) -> Result<u16> {
    let slice = buf
        .get(offset..offset + 2)
        .ok_or_else(|| NikonError::Protocol(format!("读取 u16 越界 offset={offset}")))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

#[inline]
pub fn read_u32_le(buf: &[u8], offset: usize) -> Result<u32> {
    let slice = buf
        .get(offset..offset + 4)
        .ok_or_else(|| NikonError::Protocol(format!("读取 u32 越界 offset={offset}")))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

#[inline]
pub fn read_u64_le(buf: &[u8], offset: usize) -> Result<u64> {
    let slice = buf
        .get(offset..offset + 8)
        .ok_or_else(|| NikonError::Protocol(format!("读取 u64 越界 offset={offset}")))?;
    Ok(u64::from_le_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_frame_and_cmd_resp() {
        let mut wire_buf = Vec::new();
        let req = encode_cmd_req(1, 0x9434, 42, &[0x0001_0001, 0, 0]);
        write_frame(&mut wire_buf, packet_type::CMD_REQ, &req).unwrap();

        let mut cursor = wire_buf.as_slice();
        let frame = read_frame(&mut cursor).unwrap();
        assert_eq!(frame.packet_type, packet_type::CMD_REQ);
        assert_eq!(read_u32_le(&frame.payload, 0).unwrap(), 1);
        assert_eq!(read_u16_le(&frame.payload, 4).unwrap(), 0x9434);
        assert_eq!(read_u32_le(&frame.payload, 6).unwrap(), 42);
        assert_eq!(read_u32_le(&frame.payload, 10).unwrap(), 0x0001_0001);
    }

    #[test]
    fn decode_ptp_string_handles_empty_and_unicode() {
        let empty = [0u8];
        let (s, next) = read_ptp_string(&empty, 0).unwrap();
        assert_eq!(s, "");
        assert_eq!(next, 1);

        let mut raw = vec![4u8];
        for unit in "Z8\0".encode_utf16() {
            raw.extend_from_slice(&unit.to_le_bytes());
        }
        raw.extend_from_slice(&0u16.to_le_bytes());
        let (s, next) = read_ptp_string(&raw, 0).unwrap();
        assert_eq!(s, "Z8");
        assert_eq!(next, 9);
    }
}
