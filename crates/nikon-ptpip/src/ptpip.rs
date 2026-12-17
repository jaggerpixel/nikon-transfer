//! PTP/IP 双通道 TCP 传输层（Command + Event）、大缓冲区优化与零拷贝流式接收

use std::collections::VecDeque;
use std::io::{BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::error::{ptp_code, NikonError, Result};
use crate::wire::{
    decode_cmd_resp, decode_init_command_ack, encode_cmd_req, encode_init_command_req, read_frame,
    read_frame_header, read_frame_into, read_u32_le, read_u64_le, write_frame, packet_type,
};

/// 读缓冲大小：512 KiB（减少 read_exact 系统调用频率）
const CMD_READ_BUF_CAP: usize = 512 * 1024;
/// 流式落盘拷贝块大小：256 KiB
const STREAM_COPY_BUF_CAP: usize = 256 * 1024;

/// 相机 Event 通道收到的异步事件
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraEvent {
    pub event_code: u16,
    pub tx_id: u32,
    pub params: Vec<u32>,
}

/// 单次 PTP 事务执行结果
#[derive(Debug, Clone)]
pub struct PtpTransaction {
    pub response_code: u16,
    pub params: Vec<u32>,
    pub data: Vec<u8>,
}

/// PTP/IP 底层连接客户端（持有 Command/Event 双 socket）
pub struct PtpIpTransport {
    cmd_writer: TcpStream,
    cmd_reader: BufReader<TcpStream>,
    scratch_frame: Vec<u8>,
    stream_copy_buf: Vec<u8>,
    next_tx_id: u32,
    pub connection_number: u32,
    pub camera_guid: [u8; 16],
    pub camera_name: String,
    pub initiator_guid: [u8; 16],
    events: Arc<Mutex<VecDeque<CameraEvent>>>,
    stop_event_thread: Arc<AtomicBool>,
    event_thread: Option<JoinHandle<()>>,
}

impl PtpIpTransport {
    /// 与相机 `host:port` 建立双通道 PTP/IP 连接（Command + Event 握手）
    pub fn connect(
        host: &str,
        port: u16,
        initiator_guid: [u8; 16],
        host_name: &str,
        timeout: Duration,
    ) -> Result<Self> {
        let addr = resolve_first_addr(host, port)?;

        // 1. 建立 Command TCP 通道并尽量调大 TCP 接收窗口至 4 MiB 以打满 Wi-Fi 吞吐
        let mut cmd_writer = TcpStream::connect_timeout(&addr, timeout)?;
        cmd_writer.set_nodelay(true)?;
        cmd_writer.set_read_timeout(Some(timeout))?;
        cmd_writer.set_write_timeout(Some(timeout))?;
        tune_tcp_rcvbuf(&cmd_writer, 4 * 1024 * 1024);

        let init_cmd = encode_init_command_req(&initiator_guid, host_name);
        write_frame(&mut cmd_writer, packet_type::INIT_COMMAND_REQ, &init_cmd)?;

        let ack_frame = read_frame(&mut cmd_writer)?;
        let ack = match ack_frame.packet_type {
            packet_type::INIT_COMMAND_ACK => decode_init_command_ack(&ack_frame.payload)?,
            packet_type::INIT_FAIL => {
                let reason = read_u32_le(&ack_frame.payload, 0).unwrap_or(0);
                return Err(NikonError::InitRejected { reason });
            }
            other => {
                return Err(NikonError::Protocol(format!(
                    "InitCommandReq 收到非预期响应帧类型: {other}"
                )));
            }
        };

        // 2. 建立 Event TCP 通道
        let mut event_stream = TcpStream::connect_timeout(&addr, timeout)?;
        event_stream.set_nodelay(true)?;
        event_stream.set_read_timeout(Some(timeout))?;
        event_stream.set_write_timeout(Some(timeout))?;

        write_frame(
            &mut event_stream,
            packet_type::INIT_EVENT_REQ,
            &ack.connection_number.to_le_bytes(),
        )?;

        let event_ack = read_frame(&mut event_stream)?;
        match event_ack.packet_type {
            packet_type::INIT_EVENT_ACK => {}
            packet_type::INIT_FAIL => {
                let reason = read_u32_le(&event_ack.payload, 0).unwrap_or(0);
                return Err(NikonError::InitRejected { reason });
            }
            other => {
                return Err(NikonError::Protocol(format!(
                    "InitEventReq 收到非预期响应帧类型: {other}"
                )));
            }
        }

        // 后台持续消耗 Event 通道，避免相机阻塞并收集 ObjectAdded (0x4002) 等事件
        let _ = event_stream.set_read_timeout(Some(Duration::from_millis(500)));
        let events = Arc::new(Mutex::new(VecDeque::with_capacity(64)));
        let stop_event_thread = Arc::new(AtomicBool::new(false));
        let events_bg = Arc::clone(&events);
        let stop_bg = Arc::clone(&stop_event_thread);

        let event_thread = thread::Builder::new()
            .name("nikon-ptpip-events".into())
            .spawn(move || {
                while !stop_bg.load(Ordering::Relaxed) {
                    match read_frame(&mut event_stream) {
                        Ok(frame) if frame.packet_type == packet_type::EVENT => {
                            if frame.payload.len() >= 6 {
                                let event_code =
                                    u16::from_le_bytes([frame.payload[0], frame.payload[1]]);
                                let tx_id = u32::from_le_bytes([
                                    frame.payload[2],
                                    frame.payload[3],
                                    frame.payload[4],
                                    frame.payload[5],
                                ]);
                                let mut params = Vec::new();
                                let mut off = 6;
                                while off + 4 <= frame.payload.len() {
                                    params.push(u32::from_le_bytes([
                                        frame.payload[off],
                                        frame.payload[off + 1],
                                        frame.payload[off + 2],
                                        frame.payload[off + 3],
                                    ]));
                                    off += 4;
                                }
                                if let Ok(mut queue) = events_bg.lock() {
                                    if queue.len() >= 256 {
                                        queue.pop_front();
                                    }
                                    queue.push_back(CameraEvent {
                                        event_code,
                                        tx_id,
                                        params,
                                    });
                                }
                            }
                        }
                        Ok(_) => {}
                        Err(NikonError::Io(ref e))
                            if matches!(
                                e.kind(),
                                std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                            ) =>
                        {
                            continue;
                        }
                        Err(_) => break,
                    }
                }
            })
            .ok();

        let cmd_reader = BufReader::with_capacity(CMD_READ_BUF_CAP, cmd_writer.try_clone()?);

        Ok(Self {
            cmd_writer,
            cmd_reader,
            scratch_frame: Vec::with_capacity(64 * 1024),
            stream_copy_buf: vec![0u8; STREAM_COPY_BUF_CAP],
            next_tx_id: 1,
            connection_number: ack.connection_number,
            camera_guid: ack.camera_guid,
            camera_name: ack.camera_name,
            initiator_guid,
            events,
            stop_event_thread,
            event_thread,
        })
    }

    /// 取出当前已缓存的相机异步事件
    pub fn drain_events(&self) -> Vec<CameraEvent> {
        self.events
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default()
    }

    /// 设置 Command Socket 读写超时
    pub fn set_timeout(&mut self, timeout: Duration) -> Result<()> {
        self.cmd_writer.set_read_timeout(Some(timeout))?;
        self.cmd_writer.set_write_timeout(Some(timeout))?;
        Ok(())
    }

    /// 执行一次完整 PTP 事务；遇到 `DEVICE_BUSY (0x2019)` 时按给定次数自动退避重试
    pub fn transact_with_retry(
        &mut self,
        opcode: u16,
        params: &[u32],
        data_out: Option<&[u8]>,
        max_busy_retries: usize,
    ) -> Result<PtpTransaction> {
        let mut attempt = 0usize;
        loop {
            let tx = self.transact_once(opcode, params, data_out)?;
            if tx.response_code == ptp_code::DEVICE_BUSY && attempt < max_busy_retries {
                attempt += 1;
                thread::sleep(Duration::from_millis(120 * attempt as u64));
                continue;
            }
            return Ok(tx);
        }
    }

    /// 执行单次 PTP 事务（使用大读缓冲减少系统调用开销）
    pub fn transact_once(
        &mut self,
        opcode: u16,
        params: &[u32],
        data_out: Option<&[u8]>,
    ) -> Result<PtpTransaction> {
        let tx_id = self.next_tx_id;
        self.next_tx_id = self.next_tx_id.wrapping_add(1).max(1);

        let data_phase = if data_out.is_some() { 2 } else { 1 };
        let req = encode_cmd_req(data_phase, opcode, tx_id, params);
        write_frame(&mut self.cmd_writer, packet_type::CMD_REQ, &req)?;

        if let Some(payload) = data_out {
            self.send_data_phase(tx_id, payload)?;
        }

        let mut data_in = Vec::new();
        let mut expected_data_len: Option<usize> = None;

        loop {
            let ptype = read_frame_into(&mut self.cmd_reader, &mut self.scratch_frame)?;
            match ptype {
                packet_type::START_DATA => {
                    if self.scratch_frame.len() < 12 {
                        return Err(NikonError::Protocol("StartData 长度不足 12 字节".into()));
                    }
                    let frame_tx = read_u32_le(&self.scratch_frame, 0)?;
                    if frame_tx != tx_id {
                        return Err(NikonError::Protocol(format!(
                            "StartData tx_id 不匹配: got={frame_tx}, want={tx_id}"
                        )));
                    }
                    let total_bytes = read_u64_le(&self.scratch_frame, 4)? as usize;
                    expected_data_len = Some(total_bytes);
                    data_in.reserve(total_bytes.min(48 * 1024 * 1024));
                }
                packet_type::DATA | packet_type::END_DATA => {
                    if self.scratch_frame.len() < 4 {
                        return Err(NikonError::Protocol("Data/EndData 缺少 tx_id".into()));
                    }
                    let frame_tx = read_u32_le(&self.scratch_frame, 0)?;
                    if frame_tx != tx_id {
                        return Err(NikonError::Protocol(format!(
                            "Data tx_id 不匹配: got={frame_tx}, want={tx_id}"
                        )));
                    }
                    data_in.extend_from_slice(&self.scratch_frame[4..]);
                }
                packet_type::CMD_RESP => {
                    let resp = decode_cmd_resp(&self.scratch_frame)?;
                    if resp.tx_id != tx_id {
                        return Err(NikonError::Protocol(format!(
                            "CmdResp tx_id 不匹配: got={}, want={tx_id}",
                            resp.tx_id
                        )));
                    }
                    if let Some(exp) = expected_data_len {
                        if resp.response_code == ptp_code::OK && data_in.len() < exp {
                            return Err(NikonError::Protocol(format!(
                                "数据包长度不足: got={}, expected={exp}",
                                data_in.len()
                            )));
                        }
                    }
                    return Ok(PtpTransaction {
                        response_code: resp.response_code,
                        params: resp.params,
                        data: data_in,
                    });
                }
                other => {
                    return Err(NikonError::Protocol(format!(
                        "等待事务 0x{opcode:04X} 响应时收到意外帧类型: {other}"
                    )));
                }
            }
        }
    }

    /// 零拷贝高速流式接收：直接把 socket 中的 Data/EndData 帧流式写入磁盘/Sink，避免大包堆内存重复拷贝
    pub fn transact_to_writer<W: Write>(
        &mut self,
        opcode: u16,
        params: &[u32],
        writer: &mut W,
        mut on_chunk: impl FnMut(u64, Option<u64>) -> Result<()>,
    ) -> Result<(u16, Vec<u32>, u64)> {
        let tx_id = self.next_tx_id;
        self.next_tx_id = self.next_tx_id.wrapping_add(1).max(1);

        let req = encode_cmd_req(1, opcode, tx_id, params);
        write_frame(&mut self.cmd_writer, packet_type::CMD_REQ, &req)?;

        let mut total_expected: Option<u64> = None;
        let mut received: u64 = 0;
        let mut last_notify = Instant::now();
        let mut last_notify_bytes = 0u64;

        loop {
            let (ptype, payload_len) = read_frame_header(&mut self.cmd_reader)?;
            match ptype {
                packet_type::START_DATA => {
                    self.scratch_frame.resize(payload_len, 0);
                    if payload_len > 0 {
                        self.cmd_reader.read_exact(&mut self.scratch_frame)?;
                    }
                    if payload_len < 12 {
                        return Err(NikonError::Protocol("StartData 长度不足 12 字节".into()));
                    }
                    let frame_tx = read_u32_le(&self.scratch_frame, 0)?;
                    if frame_tx != tx_id {
                        return Err(NikonError::Protocol("StartData tx_id 不匹配".into()));
                    }
                    total_expected = Some(read_u64_le(&self.scratch_frame, 4)?);
                }
                packet_type::DATA | packet_type::END_DATA => {
                    if payload_len < 4 {
                        return Err(NikonError::Protocol("Data/EndData 缺少 tx_id".into()));
                    }
                    let mut tx_bytes = [0u8; 4];
                    self.cmd_reader.read_exact(&mut tx_bytes)?;
                    let frame_tx = u32::from_le_bytes(tx_bytes);
                    if frame_tx != tx_id {
                        return Err(NikonError::Protocol("Data tx_id 不匹配".into()));
                    }

                    let mut rem = payload_len - 4;
                    while rem > 0 {
                        let want = rem.min(self.stream_copy_buf.len());
                        self.cmd_reader.read_exact(&mut self.stream_copy_buf[..want])?;
                        writer.write_all(&self.stream_copy_buf[..want])?;
                        rem -= want;
                        received += want as u64;

                        // 节流回调（每 ~256 KiB 或 60ms 通知一次 UI，避免主线程刷新卡顿慢传输）
                        if received - last_notify_bytes >= 262_144
                            || last_notify.elapsed() >= Duration::from_millis(60)
                        {
                            last_notify_bytes = received;
                            last_notify = Instant::now();
                            on_chunk(received, total_expected)?;
                        }
                    }
                }
                packet_type::CMD_RESP => {
                    self.scratch_frame.resize(payload_len, 0);
                    if payload_len > 0 {
                        self.cmd_reader.read_exact(&mut self.scratch_frame)?;
                    }
                    let resp = decode_cmd_resp(&self.scratch_frame)?;
                    if resp.tx_id != tx_id {
                        return Err(NikonError::Protocol("CmdResp tx_id 不匹配".into()));
                    }
                    writer.flush()?;
                    if received > last_notify_bytes {
                        on_chunk(received, total_expected)?;
                    }
                    return Ok((resp.response_code, resp.params, received));
                }
                other => {
                    return Err(NikonError::Protocol(format!(
                        "流式事务 0x{opcode:04X} 收到意外帧类型: {other}"
                    )));
                }
            }
        }
    }

    fn send_data_phase(&mut self, tx_id: u32, payload: &[u8]) -> Result<()> {
        let mut start_buf = [0u8; 12];
        start_buf[0..4].copy_from_slice(&tx_id.to_le_bytes());
        start_buf[4..12].copy_from_slice(&(payload.len() as u64).to_le_bytes());
        write_frame(&mut self.cmd_writer, packet_type::START_DATA, &start_buf)?;

        let chunk_max = 65536usize;
        if payload.is_empty() {
            write_frame(
                &mut self.cmd_writer,
                packet_type::END_DATA,
                &tx_id.to_le_bytes(),
            )?;
            return Ok(());
        }

        let mut offset = 0usize;
        while offset < payload.len() {
            let end = (offset + chunk_max).min(payload.len());
            let is_last = end == payload.len();
            let ptype = if is_last {
                packet_type::END_DATA
            } else {
                packet_type::DATA
            };
            let mut buf = Vec::with_capacity(4 + (end - offset));
            buf.extend_from_slice(&tx_id.to_le_bytes());
            buf.extend_from_slice(&payload[offset..end]);
            write_frame(&mut self.cmd_writer, ptype, &buf)?;
            offset = end;
        }
        Ok(())
    }
}

impl Drop for PtpIpTransport {
    fn drop(&mut self) {
        self.stop_event_thread.store(true, Ordering::Relaxed);
        let _ = self.cmd_writer.shutdown(std::net::Shutdown::Both);
        if let Some(handle) = self.event_thread.take() {
            let _ = handle.join();
        }
    }
}

fn resolve_first_addr(host: &str, port: u16) -> Result<SocketAddr> {
    let mut addrs = (host, port).to_socket_addrs()?;
    addrs.next().ok_or_else(|| {
        NikonError::InvalidArgument(format!("无法解析相机地址: {host}:{port}"))
    })
}

/// 调整 POSIX Socket 接收缓冲区 (SO_RCVBUF) 以提升局域网大文件连续吞吐
#[cfg(unix)]
fn tune_tcp_rcvbuf(stream: &TcpStream, size_bytes: i32) {
    use std::os::fd::AsRawFd;

    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
    const SOL_SOCKET: i32 = 0xFFFF;
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
    const SO_RCVBUF: i32 = 0x1002;

    #[cfg(any(target_os = "linux", target_os = "android"))]
    const SOL_SOCKET: i32 = 1;
    #[cfg(any(target_os = "linux", target_os = "android"))]
    const SO_RCVBUF: i32 = 8;

    extern "C" {
        fn setsockopt(
            socket: i32,
            level: i32,
            option_name: i32,
            option_value: *const std::ffi::c_void,
            option_len: u32,
        ) -> i32;
    }

    let val = size_bytes;
    unsafe {
        let _ = setsockopt(
            stream.as_raw_fd(),
            SOL_SOCKET,
            SO_RCVBUF,
            (&val as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );
    }
}

#[cfg(not(unix))]
fn tune_tcp_rcvbuf(_stream: &TcpStream, _size_bytes: i32) {}
