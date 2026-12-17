//! 本地 Mock 尼康 PTP/IP 相机端到端集成测试
//!
//! 模拟一台支持以下能力的尼康相机：
//! - InitCommandReq/Ack + InitEventReq/Ack 双通道握手
//! - GetDeviceInfo (0x1001) & OpenSession (0x1002)
//! - GetStorageIDs (0x1004) & GetStorageInfo (0x1005)
//! - 0x9434 极速目录返回 (NEF + JPG)
//! - 0x9421 64位大小查询 & 0x9431 分片读取（含 NEF 内嵌 JPEG 提取与断点续传下载）

use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use nikon_ptpip::wire::{
    encode_utf16le_z, packet_type, read_frame, read_u16_le, read_u32_le, write_frame,
};
use nikon_ptpip::{
    build_builtin_pc_dataset, generate_initiator_guid, DownloadOptions, MediaKind, NikonSession,
};

fn encode_ptp_str(s: &str) -> Vec<u8> {
    if s.is_empty() {
        return vec![0];
    }
    let utf16 = encode_utf16le_z(s);
    let char_count = (utf16.len() / 2) as u8;
    let mut out = Vec::with_capacity(1 + utf16.len());
    out.push(char_count);
    out.extend_from_slice(&utf16);
    out
}

fn build_mock_nef() -> (Vec<u8>, Vec<u8>) {
    // 构造带合法 IFD0 + SubIFD0 的模拟 NEF，其中内嵌一个 1024 字节假 JPEG（FF D8 ... FF D9）
    let mut embedded_jpg = vec![0xABu8; 1024];
    embedded_jpg[0] = 0xFF;
    embedded_jpg[1] = 0xD8;
    embedded_jpg[1022] = 0xFF;
    embedded_jpg[1023] = 0xD9;

    let mut nef = vec![0u8; 4096];
    nef[0..4].copy_from_slice(&[b'I', b'I', 0x2A, 0x00]);
    nef[4..8].copy_from_slice(&8u32.to_le_bytes());

    let push_entry = |dst: &mut Vec<u8>, tag: u16, ty: u16, cnt: u32, val: u32| {
        dst.extend_from_slice(&tag.to_le_bytes());
        dst.extend_from_slice(&ty.to_le_bytes());
        dst.extend_from_slice(&cnt.to_le_bytes());
        dst.extend_from_slice(&val.to_le_bytes());
    };

    let mut ifd0 = Vec::new();
    ifd0.extend_from_slice(&1u16.to_le_bytes());
    push_entry(&mut ifd0, 0x014A, 13, 1, 100);
    ifd0.extend_from_slice(&0u32.to_le_bytes());
    nef[8..8 + ifd0.len()].copy_from_slice(&ifd0);

    let mut subifd = Vec::new();
    subifd.extend_from_slice(&2u16.to_le_bytes());
    push_entry(&mut subifd, 0x0201, 4, 1, 2048);
    push_entry(&mut subifd, 0x0202, 4, 1, embedded_jpg.len() as u32);
    subifd.extend_from_slice(&0u32.to_le_bytes());
    nef[100..100 + subifd.len()].copy_from_slice(&subifd);

    nef[2048..2048 + embedded_jpg.len()].copy_from_slice(&embedded_jpg);
    (nef, embedded_jpg)
}

fn send_data_and_ok<W: std::io::Write>(w: &mut W, tx_id: u32, data: &[u8]) {
    let mut start = [0u8; 12];
    start[0..4].copy_from_slice(&tx_id.to_le_bytes());
    start[4..12].copy_from_slice(&(data.len() as u64).to_le_bytes());
    write_frame(w, packet_type::START_DATA, &start).unwrap();

    let mut end_buf = Vec::with_capacity(4 + data.len());
    end_buf.extend_from_slice(&tx_id.to_le_bytes());
    end_buf.extend_from_slice(data);
    write_frame(w, packet_type::END_DATA, &end_buf).unwrap();

    send_ok(w, tx_id);
}

fn send_ok<W: std::io::Write>(w: &mut W, tx_id: u32) {
    let mut resp = [0u8; 6];
    resp[0..2].copy_from_slice(&0x2001u16.to_le_bytes());
    resp[2..6].copy_from_slice(&tx_id.to_le_bytes());
    write_frame(w, packet_type::CMD_RESP, &resp).unwrap();
}

#[test]
fn end_to_end_mock_camera_transfer() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (mock_nef, expected_jpg) = build_mock_nef();

    let server = thread::spawn(move || {
        let (mut cmd_sock, _) = listener.accept().unwrap();
        let init_req = read_frame(&mut cmd_sock).unwrap();
        assert_eq!(init_req.packet_type, packet_type::INIT_COMMAND_REQ);

        let mut ack = Vec::new();
        ack.extend_from_slice(&7u32.to_le_bytes());
        ack.extend_from_slice(&[0x55u8; 16]);
        ack.extend_from_slice(&encode_utf16le_z("NIKON Z8 Mock"));
        ack.extend_from_slice(&0x0001_0000u32.to_le_bytes());
        write_frame(&mut cmd_sock, packet_type::INIT_COMMAND_ACK, &ack).unwrap();

        let (mut evt_sock, _) = listener.accept().unwrap();
        let evt_req = read_frame(&mut evt_sock).unwrap();
        assert_eq!(evt_req.packet_type, packet_type::INIT_EVENT_REQ);
        write_frame(&mut evt_sock, packet_type::INIT_EVENT_ACK, &[]).unwrap();

        let mut pc_slots: std::collections::HashMap<u32, Vec<u8>> = std::collections::HashMap::new();
        for sid in 201..=209 {
            pc_slots.insert(sid, vec![0u8; 36]);
        }

        while let Ok(frame) = read_frame(&mut cmd_sock) {
            if frame.packet_type != packet_type::CMD_REQ {
                break;
            }
            let data_phase = read_u32_le(&frame.payload, 0).unwrap();
            let opcode = read_u16_le(&frame.payload, 4).unwrap();
            let tx_id = read_u32_le(&frame.payload, 6).unwrap();
            let mut params = Vec::new();
            let mut off = 10;
            while off + 4 <= frame.payload.len() {
                params.push(read_u32_le(&frame.payload, off).unwrap());
                off += 4;
            }

            let mut data_out = Vec::new();
            if data_phase == 2 {
                loop {
                    let df = read_frame(&mut cmd_sock).unwrap();
                    match df.packet_type {
                        packet_type::START_DATA => {}
                        packet_type::DATA => data_out.extend_from_slice(&df.payload[4..]),
                        packet_type::END_DATA => {
                            data_out.extend_from_slice(&df.payload[4..]);
                            break;
                        }
                        _ => break,
                    }
                }
            }

            match opcode {
                0x1002 | 0x9439 | 0x9435 | 0x1003 => send_ok(&mut cmd_sock, tx_id),
                0x90CC => {
                    let sid = params[0];
                    let bytes = pc_slots.get(&sid).cloned().unwrap_or_else(|| vec![0u8; 36]);
                    send_data_and_ok(&mut cmd_sock, tx_id, &bytes);
                }
                0x90CD => {
                    let sid = params[0];
                    pc_slots.insert(sid, data_out);
                    send_ok(&mut cmd_sock, tx_id);
                }
                0x90CE => {
                    let sid = params[0];
                    pc_slots.insert(sid, vec![0u8; 36]);
                    send_ok(&mut cmd_sock, tx_id);
                }
                0x1004 => {
                    let mut d = Vec::new();
                    d.extend_from_slice(&1u32.to_le_bytes());
                    d.extend_from_slice(&0x0001_0001u32.to_le_bytes());
                    send_data_and_ok(&mut cmd_sock, tx_id, &d);
                }
                0x1005 => {
                    let mut d = vec![0u8; 26];
                    d[6..14].copy_from_slice(&(64_000_000_000u64).to_le_bytes());
                    d[14..22].copy_from_slice(&(32_000_000_000u64).to_le_bytes());
                    d.extend_from_slice(&encode_ptp_str("CFexpress Slot 1"));
                    d.extend_from_slice(&encode_ptp_str("NIKON Z8"));
                    send_data_and_ok(&mut cmd_sock, tx_id, &d);
                }
                0x9434 => {
                    let mut d = Vec::new();
                    d.extend_from_slice(&100u32.to_le_bytes());
                    d.extend_from_slice(&1u32.to_le_bytes());
                    let mut rec = [0u8; 16];
                    rec[0..4].copy_from_slice(&0x0000_0001u32.to_le_bytes());
                    rec[9] = 10;
                    rec[10] = 20;
                    rec[11] = 15;
                    rec[12] = 9;
                    rec[13] = 12;
                    rec[14..16].copy_from_slice(&2026u16.to_le_bytes());
                    d.extend_from_slice(&rec);
                    send_data_and_ok(&mut cmd_sock, tx_id, &d);
                }
                0x9421 => {
                    let sz = mock_nef.len() as u64;
                    send_data_and_ok(&mut cmd_sock, tx_id, &sz.to_le_bytes());
                }
                0x1009 => {
                    send_data_and_ok(&mut cmd_sock, tx_id, &mock_nef);
                }
                0x9431 => {
                    let offset = ((params[2] as u64) << 32) | (params[1] as u64);
                    let max_len = params[3] as usize;
                    let start = (offset as usize).min(mock_nef.len());
                    let end = start.saturating_add(max_len).min(mock_nef.len());
                    send_data_and_ok(&mut cmd_sock, tx_id, &mock_nef[start..end]);
                }
                _ => send_ok(&mut cmd_sock, tx_id),
            }
        }
    });

    let guid = generate_initiator_guid();
    let mut session =
        NikonSession::connect("127.0.0.1", port, guid, "MacTest", Duration::from_secs(3)).unwrap();
    assert_eq!(session.camera_name(), "NIKON Z8 Mock");

    let storages = session.list_storages().unwrap();
    assert_eq!(storages.len(), 1);
    assert_eq!(storages[0].description, "CFexpress Slot 1");

    let media = session.list_media(storages[0].storage_id).unwrap();
    assert_eq!(media.len(), 1);
    assert_eq!(media[0].kind, MediaKind::RawNef);

    let preview = session
        .get_nef_embedded_preview(media[0].handle, None)
        .unwrap();
    assert_eq!(preview, expected_jpg);

    let hd_thumb = session
        .get_hd_thumbnail(media[0].handle, MediaKind::RawNef, None)
        .unwrap();
    assert_eq!(hd_thumb, expected_jpg);

    let large_preview = session
        .get_large_preview(media[0].handle, MediaKind::RawNef, None)
        .unwrap();
    assert_eq!(large_preview, expected_jpg);

    let tmp_dir = std::env::temp_dir().join("nikon_mock_e2e_out");
    let dest = tmp_dir.join("DSC_0001.NEF");
    let opts = DownloadOptions {
        chunk_size: 1024,
        resume_partial: false,
    };
    let downloaded = session
        .download_to_file(media[0].handle, "DSC_0001.NEF", &dest, None, &opts, None, |_| {})
        .unwrap();
    assert_eq!(downloaded, 4096);
    assert_eq!(std::fs::read(&dest).unwrap().len(), 4096);

    let ds = build_builtin_pc_dataset("Z7II-WARM", 3, 2, 1, 2, 0, 2, 0);
    let written_slot = session.write_picture_control_slot(1, &ds).unwrap();
    assert_eq!(written_slot.name, "Z7II-WARM");
    let slots = session.list_picture_control_slots().unwrap();
    assert_eq!(slots.len(), 9);
    assert_eq!(slots[0].name, "Z7II-WARM");
    session.delete_picture_control_slot(1).unwrap();

    session.close().unwrap();
    let _ = server.join();
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn expeed7_fallback_skips_full_scan_and_uses_get_thumb_for_plain_jpeg() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let op_9434_calls = Arc::new(AtomicUsize::new(0));
    let op_1008_calls = Arc::new(AtomicUsize::new(0));
    let op_9431_calls = Arc::new(AtomicUsize::new(0));
    let op_101b_calls = Arc::new(AtomicUsize::new(0));

    let c_9434 = Arc::clone(&op_9434_calls);
    let c_1008 = Arc::clone(&op_1008_calls);
    let c_9431 = Arc::clone(&op_9431_calls);
    let c_101b = Arc::clone(&op_101b_calls);

    // 模拟 4MB 无 MPF 的普通 JPEG，以及 160x120 GetThumb 缩略图
    let mut big_jpeg = vec![0x11u8; 4 * 1024 * 1024];
    big_jpeg[0..4].copy_from_slice(&[0xFF, 0xD8, 0xFF, 0xE0]);
    let big_jpeg_len = big_jpeg.len() as u64;
    let thumb_jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0xFF, 0xD9];
    let thumb_clone = thumb_jpeg.clone();

    let send_err = |w: &mut std::net::TcpStream, tx_id: u32, code: u16| {
        let mut resp = [0u8; 6];
        resp[0..2].copy_from_slice(&code.to_le_bytes());
        resp[2..6].copy_from_slice(&tx_id.to_le_bytes());
        write_frame(w, packet_type::CMD_RESP, &resp).unwrap();
    };

    let server = thread::spawn(move || {
        let (mut cmd_sock, _) = listener.accept().unwrap();
        let _ = read_frame(&mut cmd_sock).unwrap();
        let mut ack = Vec::new();
        ack.extend_from_slice(&8u32.to_le_bytes());
        ack.extend_from_slice(&[0x66u8; 16]);
        ack.extend_from_slice(&encode_utf16le_z("NIKON Z50 II Mock"));
        ack.extend_from_slice(&0x0001_0000u32.to_le_bytes());
        write_frame(&mut cmd_sock, packet_type::INIT_COMMAND_ACK, &ack).unwrap();

        let (mut evt_sock, _) = listener.accept().unwrap();
        let _ = read_frame(&mut evt_sock).unwrap();
        write_frame(&mut evt_sock, packet_type::INIT_EVENT_ACK, &[]).unwrap();

        while let Ok(frame) = read_frame(&mut cmd_sock) {
            if frame.packet_type != packet_type::CMD_REQ {
                break;
            }
            let opcode = read_u16_le(&frame.payload, 4).unwrap();
            let tx_id = read_u32_le(&frame.payload, 6).unwrap();
            let mut params = Vec::new();
            let mut off = 10;
            while off + 4 <= frame.payload.len() {
                params.push(read_u32_le(&frame.payload, off).unwrap());
                off += 4;
            }
            match opcode {
                0x1002 | 0x9439 | 0x9435 | 0x1003 => send_ok(&mut cmd_sock, tx_id),
                0x9434 => {
                    c_9434.fetch_add(1, Ordering::Relaxed);
                    send_err(&mut cmd_sock, tx_id, 0x2005); // OPERATION_NOT_SUPPORTED
                }
                0x1007 => {
                    let mut d = Vec::new();
                    d.extend_from_slice(&40u32.to_le_bytes());
                    for i in 1..=40u32 {
                        d.extend_from_slice(&(0x2100_0000 | i).to_le_bytes());
                    }
                    send_data_and_ok(&mut cmd_sock, tx_id, &d);
                }
                0x1008 => {
                    c_1008.fetch_add(1, Ordering::Relaxed);
                    let mut d = vec![0u8; 52];
                    d[0..4].copy_from_slice(&0x0001_0001u32.to_le_bytes());
                    d[4..6].copy_from_slice(&0x3801u16.to_le_bytes());
                    d[8..12].copy_from_slice(&(big_jpeg.len() as u32).to_le_bytes());
                    d.extend_from_slice(&encode_ptp_str("DSC_0001.JPG"));
                    d.extend_from_slice(&encode_ptp_str("20261217T160000"));
                    send_data_and_ok(&mut cmd_sock, tx_id, &d);
                }
                0x9431 => {
                    c_9431.fetch_add(1, Ordering::Relaxed);
                    send_err(&mut cmd_sock, tx_id, 0x2005); // OPERATION_NOT_SUPPORTED
                }
                0x101B => {
                    c_101b.fetch_add(1, Ordering::Relaxed);
                    let offset = params[1] as usize;
                    let max_len = params[2] as usize;
                    let start = offset.min(big_jpeg.len());
                    let end = start.saturating_add(max_len).min(big_jpeg.len());
                    send_data_and_ok(&mut cmd_sock, tx_id, &big_jpeg[start..end]);
                }
                0x100A => {
                    send_data_and_ok(&mut cmd_sock, tx_id, &thumb_clone);
                }
                _ => send_ok(&mut cmd_sock, tx_id),
            }
        }
    });

    let guid = generate_initiator_guid();
    let mut session =
        NikonSession::connect("127.0.0.1", port, guid, "Z50IITest", Duration::from_secs(3)).unwrap();

    // 1. list_media 回退 0x1007 时仅预取 24 次 0x1008，且后续调用不再重复尝试不支持的 0x9434
    let items = session.list_media(0x0001_0001).unwrap();
    assert_eq!(items.len(), 40);
    assert_eq!(op_1008_calls.load(Ordering::Relaxed), 24);
    let _ = session.list_media(0x0001_0001).unwrap();
    assert_eq!(op_9434_calls.load(Ordering::Relaxed), 1);

    // 2. get_hd_thumbnail 对无 MPF 的 4MB JPEG 应立即回退 0x100A，而不应分片拉取整张 4MB 原图
    let hd = session
        .get_hd_thumbnail(items[0].handle, MediaKind::Jpeg, Some(big_jpeg_len))
        .unwrap();
    assert_eq!(hd, thumb_jpeg);
    assert_eq!(op_101b_calls.load(Ordering::Relaxed), 1);

    // 3. 再次 read_partial 不应重复发送已知不支持的 0x9431
    let _ = session.read_partial(items[1].handle, 0, 1024).unwrap();
    assert_eq!(op_9431_calls.load(Ordering::Relaxed), 1);
    assert_eq!(op_101b_calls.load(Ordering::Relaxed), 2);

    session.close().unwrap();
    let _ = server.join();
}
