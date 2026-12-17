#!/usr/bin/env python3
"""
尼康 PTP/IP 二进制协议测试向量自检脚本（用于核对 wire / 0x9434 / NEF IFD 提取偏移约定）
"""

import struct


def encode_ptpip_frame(packet_type: int, payload: bytes) -> bytes:
    total_len = 8 + len(payload)
    return struct.pack("<II", total_len, packet_type) + payload


def decode_ptpip_frame(raw: bytes) -> tuple[int, bytes]:
    total_len, packet_type = struct.unpack("<II", raw[:8])
    assert total_len == len(raw), f"帧长度不匹配: {total_len} != {len(raw)}"
    return packet_type, raw[8:]


def verify_ptpip_frames() -> None:
    # CmdReq: data_phase=1, opcode=0x9434, tx_id=7, params=[0x00010001, 0, 0]
    payload = struct.pack("<IHIIII", 1, 0x9434, 7, 0x00010001, 0, 0)
    frame = encode_ptpip_frame(6, payload)
    ptype, body = decode_ptpip_frame(frame)
    assert ptype == 6
    data_phase, opcode, tx_id, sid, p1, p2 = struct.unpack("<IHIIII", body)
    assert (data_phase, opcode, tx_id, sid, p1, p2) == (1, 0x9434, 7, 0x00010001, 0, 0)


def verify_0x9434_catalog_layout() -> None:
    # Header: version=100, count=2 + 2 * 16B entries
    rec_nef = bytearray(16)
    struct.pack_into("<I", rec_nef, 0, 0x01000001)  # (handle >> 28) & 0xF == 0 => NEF
    rec_nef[9], rec_nef[10], rec_nef[11] = 5, 30, 16
    rec_nef[12], rec_nef[13] = 9, 12
    struct.pack_into("<H", rec_nef, 14, 2026)

    rec_jpg = bytearray(16)
    struct.pack_into("<I", rec_jpg, 0, 0x21000002)  # (handle >> 28) & 0xF == 2 => JPG
    rec_jpg[9], rec_jpg[10], rec_jpg[11] = 0, 31, 16
    rec_jpg[12], rec_jpg[13] = 9, 12
    struct.pack_into("<H", rec_jpg, 14, 2026)

    catalog = struct.pack("<II", 100, 2) + bytes(rec_nef) + bytes(rec_jpg)
    assert len(catalog) == 8 + 2 * 16
    ver, cnt = struct.unpack("<II", catalog[:8])
    assert ver == 100 and cnt == 2

    h0 = struct.unpack_from("<I", catalog, 8)[0]
    h1 = struct.unpack_from("<I", catalog, 24)[0]
    assert ((h0 >> 28) & 0xF) == 0
    assert ((h1 >> 28) & 0xF) == 2


def verify_nef_tiff_ifd_preview_layout() -> None:
    # 验证 LE TIFF IFD0 -> SubIFD -> JpegInterchangeFormat (0x0201 / 0x0202) 提取偏移
    buf = bytearray(4096)
    buf[0:4] = b"II\x2a\x00"
    struct.pack_into("<I", buf, 4, 8)

    # IFD0 @8: 1 entry (SubIFDs 0x014A -> 120)
    struct.pack_into("<H", buf, 8, 1)
    struct.pack_into("<HHII", buf, 10, 0x014A, 13, 1, 120)
    struct.pack_into("<I", buf, 22, 0)

    # SubIFD @120: 2 entries (0x0201 @ 2048, 0x0202 = 1024)
    struct.pack_into("<H", buf, 120, 2)
    struct.pack_into("<HHII", buf, 122, 0x0201, 4, 1, 2048)
    struct.pack_into("<HHII", buf, 134, 0x0202, 4, 1, 1024)
    struct.pack_into("<I", buf, 146, 0)

    buf[2048:2050] = b"\xff\xd8"
    buf[2048 + 1022 : 2048 + 1024] = b"\xff\xd9"

    first_ifd = struct.unpack_from("<I", buf, 4)[0]
    assert first_ifd == 8
    sub_tag, _, _, sub_off = struct.unpack_from("<HHII", buf, first_ifd + 2)
    assert sub_tag == 0x014A and sub_off == 120
    t1, _, _, jpg_off = struct.unpack_from("<HHII", buf, sub_off + 2)
    t2, _, _, jpg_len = struct.unpack_from("<HHII", buf, sub_off + 14)
    assert (t1, t2) == (0x0201, 0x0202)
    assert buf[jpg_off : jpg_off + 2] == b"\xff\xd8"
    assert buf[jpg_off + jpg_len - 2 : jpg_off + jpg_len] == b"\xff\xd9"


if __name__ == "__main__":
    verify_ptpip_frames()
    verify_0x9434_catalog_layout()
    verify_nef_tiff_ifd_preview_layout()
    print("ALL_PROTOCOL_VECTORS_OK")
