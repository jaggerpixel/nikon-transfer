//! NEF / JPEG(MPF) 高清内嵌预览提取引擎
//!
//! 解决尼康 NEF 仅解析前 64KB 容易误取到 IFD0 160x120 糊图的问题：
//! 1. 扫描头部内所有 TIFF 容器头（含 `IFD0` 与 MakerNote 内嵌预览 TIFF）以及 `0x014A SubIFDs`、`0x8769 ExifIFD`；
//! 2. 当遇到偏移超出当前缓冲的 IFD / SubIFD / MakerNote 指针时，通过传入的 `read_range` 回调按需精准拉取；
//! 3. 支持读取 `0x0201/0x0202` 与 `0x0111/0x0117` 预览区间，并通过解析 JPEG SOF (`0xC0..0xCF`) 真实宽高与像素数排序；
//! 4. 若 IFD 仍未定位到高清大图（如部分机型把预览放在前 1~2 MB 数据流里），回退执行 `FF D8 ... FF D9` JPEG 流精确雕刻。

use std::collections::HashSet;

use crate::error::{NikonError, Result};

/// 内嵌 JPEG 区间候选
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmbeddedJpegSpan {
    /// JPEG 数据在原文件中的起始偏移
    pub offset: u64,
    /// JPEG 数据长度（字节）
    pub length: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Endian {
    Little,
    Big,
}

impl Endian {
    fn u16(&self, b: &[u8], off: usize) -> Option<u16> {
        let s = b.get(off..off + 2)?;
        Some(match self {
            Self::Little => u16::from_le_bytes([s[0], s[1]]),
            Self::Big => u16::from_be_bytes([s[0], s[1]]),
        })
    }

    fn u32(&self, b: &[u8], off: usize) -> Option<u32> {
        let s = b.get(off..off + 4)?;
        Some(match self {
            Self::Little => u32::from_le_bytes([s[0], s[1], s[2], s[3]]),
            Self::Big => u32::from_be_bytes([s[0], s[1], s[2], s[3]]),
        })
    }
}

// TIFF / EXIF / Nikon MakerNote / MPF 相关标签常量
const TAG_COMPRESSION: u16 = 0x0103;
const TAG_STRIP_OFFSETS: u16 = 0x0111;
const TAG_STRIP_BYTE_COUNTS: u16 = 0x0117;
const TAG_SUB_IFDS: u16 = 0x014A;
const TAG_JPEG_INTERCHANGE_OFFSET: u16 = 0x0201;
const TAG_JPEG_INTERCHANGE_LENGTH: u16 = 0x0202;
const TAG_EXIF_IFD: u16 = 0x8769;
const TAG_MP_ENTRY: u16 = 0xB002;

/// 认定为高清预览图的最小字节阈值（避开 160x120 EXIF 小图）
const HD_PREVIEW_MIN_BYTES: u64 = 40 * 1024;
/// 认定为可用于 1:1 放大的高清预览最小字节/宽度
const LOUPE_HIGHRES_MIN_BYTES: u64 = 120 * 1024;
const LOUPE_HIGHRES_MIN_PIXELS: u64 = 960 * 640;

/// 内存切片辅助接口（从前置缓存切片直接读取，不发起外部 I/O）
pub fn find_largest_embedded_jpeg(
    header_bytes: &[u8],
    total_file_size: Option<u64>,
) -> Result<EmbeddedJpegSpan> {
    let candidates = collect_embedded_jpegs(header_bytes, total_file_size)?;
    candidates
        .into_iter()
        .max_by_key(|span| span.length)
        .ok_or(NikonError::NoEmbeddedPreview)
}

/// 从内存切片挑选网格高清预览区间（优先 `>= 40 KiB` 的最小候选，即 ~1620x1080 中清图）
pub fn find_hd_thumbnail_embedded_jpeg(
    header_bytes: &[u8],
    total_file_size: Option<u64>,
) -> Result<EmbeddedJpegSpan> {
    let candidates = collect_embedded_jpegs(header_bytes, total_file_size)?;
    if let Some(hd) = candidates
        .iter()
        .copied()
        .filter(|s| s.length >= HD_PREVIEW_MIN_BYTES)
        .min_by_key(|s| s.length)
    {
        return Ok(hd);
    }
    candidates
        .into_iter()
        .max_by_key(|s| s.length)
        .ok_or(NikonError::NoEmbeddedPreview)
}

/// 按需从相机远端文件提取高清 NEF 内嵌 JPEG 字节（彻底解决仅读 64KB 漏掉深层 SubIFD / MakerNote 预览的问题）：
/// - `prefer_hd_medium == true`：适合缩略图网格，命中 `>= 40KB` 的中清图即可，速度最快；
/// - `prefer_hd_medium == false`：适合右侧/全屏大图放大检视，追求最高像素分辨率预览（支持按需读远端 IFD 与 1MB/2MB JPEG 流雕刻）。
pub fn extract_nef_preview_on_demand<F>(
    total_file_size: Option<u64>,
    prefer_hd_medium: bool,
    mut read_range: F,
) -> Result<Vec<u8>>
where
    F: FnMut(u64, usize) -> Result<Vec<u8>>,
{
    let initial = read_range(0, 65_536)?;
    if initial.len() < 8 {
        return Err(NikonError::NoEmbeddedPreview);
    }

    // 检查是否已有嵌入在前 64KB 内的 IFD 与子 TIFF 头
    let mut remote_reads = 0usize;
    let max_remote_reads = 28usize;

    // 读取字节的统一辅助（优先命名前 64KB 本地缓冲）
    let mut fetch_exact = |offset: u64, len: usize| -> Option<Vec<u8>> {
        let end = offset.checked_add(len as u64)?;
        if end <= initial.len() as u64 {
            return Some(initial[offset as usize..end as usize].to_vec());
        }
        if let Some(total) = total_file_size {
            if end > total {
                return None;
            }
        }
        if remote_reads >= max_remote_reads || len > 8 * 1024 * 1024 {
            return None;
        }
        remote_reads += 1;
        let data = read_range(offset, len).ok()?;
        if data.len() >= len {
            Some(data[..len].to_vec())
        } else {
            None
        }
    };

    // 1. 扫描 initial 内所有可能的 TIFF 起点（offset 0 必然是，MakerNote 里也可能内嵌 TIFF 头）
    let mut tiff_bases: Vec<(u64, Endian)> = Vec::new();
    for pos in 0..initial.len().saturating_sub(8) {
        let endian = match &initial[pos..pos + 4] {
            [b'I', b'I', 0x2A, 0x00] => Endian::Little,
            [b'M', b'M', 0x00, 0x2A] => Endian::Big,
            _ => continue,
        };
        tiff_bases.push((pos as u64, endian));
        if tiff_bases.len() >= 8 {
            break;
        }
    }

    let mut candidate_spans: Vec<EmbeddedJpegSpan> = Vec::new();
    let mut seen_spans = HashSet::new();

    for (base, endian) in tiff_bases {
        let first_ifd_rel = match fetch_exact(base + 4, 4).and_then(|b| endian.u32(&b, 0)) {
            Some(v) if v >= 8 => v as u64,
            _ => continue,
        };

        let mut ifd_queue = vec![base + first_ifd_rel];
        let mut visited_ifds = HashSet::new();

        while let Some(ifd_abs) = ifd_queue.pop() {
            if visited_ifds.len() >= 24 || !visited_ifds.insert(ifd_abs) {
                continue;
            }
            let Some(cnt_bytes) = fetch_exact(ifd_abs, 2) else {
                continue;
            };
            let entry_count = endian.u16(&cnt_bytes, 0).unwrap_or(0) as usize;
            if entry_count == 0 || entry_count > 128 {
                continue;
            }
            let table_len = entry_count * 12 + 4;
            let Some(table) = fetch_exact(ifd_abs + 2, table_len) else {
                continue;
            };

            let mut compression: Option<u32> = None;
            let mut jpeg_off: Option<u64> = None;
            let mut jpeg_len: Option<u64> = None;
            let mut strip_offs: Vec<u64> = Vec::new();
            let mut strip_lens: Vec<u64> = Vec::new();

            for i in 0..entry_count {
                let off = i * 12;
                let tag = endian.u16(&table, off).unwrap_or(0);
                let field_type = endian.u16(&table, off + 2).unwrap_or(0);
                let count = endian.u32(&table, off + 4).unwrap_or(0);
                let val_bytes = &table[off + 8..off + 12];

                let want_tag = matches!(
                    tag,
                    TAG_COMPRESSION
                        | TAG_JPEG_INTERCHANGE_OFFSET
                        | TAG_JPEG_INTERCHANGE_LENGTH
                        | TAG_STRIP_OFFSETS
                        | TAG_STRIP_BYTE_COUNTS
                        | TAG_SUB_IFDS
                        | TAG_EXIF_IFD
                        | 0x0011 // Nikon MakerNote PreviewIFD 指针
                );
                if !want_tag {
                    continue;
                }

                let values = read_tag_u32_values(
                    endian,
                    base,
                    field_type,
                    count,
                    val_bytes,
                    &mut fetch_exact,
                );
                match tag {
                    TAG_COMPRESSION => compression = values.first().copied().map(|v| v as u32),
                    TAG_JPEG_INTERCHANGE_OFFSET => jpeg_off = values.first().copied(),
                    TAG_JPEG_INTERCHANGE_LENGTH => jpeg_len = values.first().copied(),
                    TAG_STRIP_OFFSETS => strip_offs = values,
                    TAG_STRIP_BYTE_COUNTS => strip_lens = values,
                    TAG_SUB_IFDS | TAG_EXIF_IFD | 0x0011 => {
                        for rel in values {
                            if rel >= 8 {
                                // 注意 MakerNote 0x0011 可能是相对于 TIFF base 的偏移
                                ifd_queue.push(base + rel);
                            }
                        }
                    }
                    _ => {}
                }
            }

            if let (Some(rel_o), Some(l)) = (jpeg_off, jpeg_len) {
                let abs_o = base + rel_o;
                if is_valid_span(abs_o, l, total_file_size) && seen_spans.insert((abs_o, l)) {
                    candidate_spans.push(EmbeddedJpegSpan {
                        offset: abs_o,
                        length: l,
                    });
                }
            }

            if strip_offs.len() == 1 && strip_lens.len() == 1 {
                let abs_o = base + strip_offs[0];
                let l = strip_lens[0];
                // 很多相机的预览 Strip 未写 Compression 或写为 6/7（排除明显的 RAW 大图 Compression=34713 / 1）
                let excluded_raw = matches!(compression, Some(1 | 32767..=65535));
                if !excluded_raw
                    && is_valid_span(abs_o, l, total_file_size)
                    && l <= 16 * 1024 * 1024
                    && seen_spans.insert((abs_o, l))
                {
                    candidate_spans.push(EmbeddedJpegSpan {
                        offset: abs_o,
                        length: l,
                    });
                }
            }

            // 沿 NextIFD 链表继续遍历
            if let Some(next_rel) = endian.u32(&table, entry_count * 12) {
                if next_rel >= 8 {
                    ifd_queue.push(base + next_rel as u64);
                }
            }
        }
    }

    // 2. 选择要验证的候选区间：
    //    - 若 prefer_hd_medium：优先 >= 40KB 中较小者（约 1620x1080），否则最大者；
    //    - 若 !prefer_hd_medium（大图检视）：按 length 降序排列，拉取真正 JPEG 并用 SOF 像素检查确认高清！
    if prefer_hd_medium {
        const MAX_GRID_NEF_PREVIEW_BYTES: u64 = 2 * 1024 * 1024 + 512 * 1024;
        if let Some(span) = candidate_spans
            .iter()
            .copied()
            .filter(|s| s.length >= HD_PREVIEW_MIN_BYTES && s.length <= MAX_GRID_NEF_PREVIEW_BYTES)
            .min_by_key(|s| s.length)
            .or_else(|| {
                candidate_spans
                    .iter()
                    .copied()
                    .filter(|s| s.length <= MAX_GRID_NEF_PREVIEW_BYTES)
                    .max_by_key(|s| s.length)
            })
        {
            if let Ok(bytes) = download_span(&initial, span, &mut read_range) {
                return Ok(bytes);
            }
        }
    } else {
        let mut by_size_desc = candidate_spans.clone();
        by_size_desc.sort_by(|a, b| b.length.cmp(&a.length));

        let mut best_fallback: Option<(u64, Vec<u8>)> = None;
        for span in by_size_desc.into_iter().take(6) {
            let Ok(bytes) = download_span(&initial, span, &mut read_range) else {
                continue;
            };
            let pixels = parse_jpeg_dimensions(&bytes)
                .map(|(w, h)| (w as u64) * (h as u64))
                .unwrap_or(0);
            if pixels >= LOUPE_HIGHRES_MIN_PIXELS || span.length >= LOUPE_HIGHRES_MIN_BYTES {
                return Ok(bytes);
            }
            if best_fallback
                .as_ref()
                .is_none_or(|(best_px, _)| pixels > *best_px)
            {
                best_fallback = Some((pixels, bytes));
            }
        }

        // 3. 如果 IFD 解析只拿到了 <120KB 小缩略图，回退到 DeskImage `w52::P` 同款策略：
        //    读取前 1 MiB / 2 MiB 直接雕刻最高分辨率 `FF D8 ... FF D9` JPEG 流！
        for target_prefix in [1_048_576usize, 2_097_152usize] {
            let max_prefix = total_file_size
                .map(|t| (t as usize).min(target_prefix))
                .unwrap_or(target_prefix);
            let mut prefix_buf = initial.clone();
            if prefix_buf.len() < max_prefix {
                if let Ok(rest) =
                    read_range(prefix_buf.len() as u64, max_prefix - prefix_buf.len())
                {
                    prefix_buf.extend_from_slice(&rest);
                }
            }
            if let Some((pixels, carved)) = carve_highest_res_jpeg(&prefix_buf) {
                let best_px = best_fallback.as_ref().map(|(p, _)| *p).unwrap_or(0);
                if pixels > best_px {
                    best_fallback = Some((pixels, carved));
                }
                if pixels >= LOUPE_HIGHRES_MIN_PIXELS {
                    break;
                }
            }
        }

        if let Some((_, bytes)) = best_fallback {
            return Ok(bytes);
        }
    }

    Err(NikonError::NoEmbeddedPreview)
}

fn download_span<F>(
    initial: &[u8],
    span: EmbeddedJpegSpan,
    read_range: &mut F,
) -> Result<Vec<u8>>
where
    F: FnMut(u64, usize) -> Result<Vec<u8>>,
{
    let start = span.offset as usize;
    let end = span.offset.saturating_add(span.length);
    let mut jpeg_buf = Vec::with_capacity(span.length as usize);

    let prefix_len = initial.len() as u64;
    let mut cursor = span.offset;
    if span.offset < prefix_len {
        let copy_end = end.min(prefix_len) as usize;
        jpeg_buf.extend_from_slice(&initial[start..copy_end]);
        cursor = copy_end as u64;
    }

    // 以 2 MiB 大分片一次或少次读完预览 JPEG，避免小包往返延迟
    let chunk_step = 2 * 1024 * 1024usize;
    while cursor < end {
        let want = ((end - cursor) as usize).min(chunk_step);
        let piece = read_range(cursor, want)?;
        if piece.is_empty() {
            break;
        }
        cursor += piece.len() as u64;
        jpeg_buf.extend_from_slice(&piece);
    }

    if jpeg_buf.len() < 4 || jpeg_buf[0] != 0xFF || jpeg_buf[1] != 0xD8 {
        return Err(NikonError::NoEmbeddedPreview);
    }
    Ok(jpeg_buf)
}

fn read_tag_u32_values<F>(
    endian: Endian,
    tiff_base: u64,
    field_type: u16,
    count: u32,
    inline_val: &[u8],
    fetch_exact: &mut F,
) -> Vec<u64>
where
    F: FnMut(u64, usize) -> Option<Vec<u8>>,
{
    let elem_size = match field_type {
        3 => 2usize,      // SHORT
        4 | 13 => 4usize, // LONG / IFD
        _ => return Vec::new(),
    };
    if count == 0 || count > 32 {
        return Vec::new();
    }
    let total_bytes = (count as usize) * elem_size;
    if total_bytes <= 4 {
        let mut out = Vec::with_capacity(count as usize);
        for i in 0..(count as usize) {
            let off = i * elem_size;
            let val = if elem_size == 2 {
                endian.u16(inline_val, off).map(u64::from)
            } else {
                endian.u32(inline_val, off).map(u64::from)
            };
            if let Some(v) = val {
                out.push(v);
            }
        }
        return out;
    }

    let Some(rel_ptr) = endian.u32(inline_val, 0) else {
        return Vec::new();
    };
    let Some(raw) = fetch_exact(tiff_base + rel_ptr as u64, total_bytes) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(count as usize);
    for i in 0..(count as usize) {
        let off = i * elem_size;
        let val = if elem_size == 2 {
            endian.u16(&raw, off).map(u64::from)
        } else {
            endian.u32(&raw, off).map(u64::from)
        };
        if let Some(v) = val {
            out.push(v);
        }
    }
    out
}

/// 解析 JPEG SOF (`0xC0..0xCF`，排除 DHT/DAC `C4/C8/CC`) 的图像真实像素宽高
pub fn parse_jpeg_dimensions(jpeg: &[u8]) -> Option<(u32, u32)> {
    if jpeg.len() < 12 || jpeg[0] != 0xFF || jpeg[1] != 0xD8 {
        return None;
    }
    let mut pos = 2usize;
    while pos + 4 <= jpeg.len() {
        if jpeg[pos] != 0xFF {
            pos += 1;
            continue;
        }
        while pos + 1 < jpeg.len() && jpeg[pos + 1] == 0xFF {
            pos += 1;
        }
        let marker = *jpeg.get(pos + 1)?;
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        if matches!(marker, 0x01 | 0xD0..=0xD8) {
            pos += 2;
            continue;
        }
        let seg_len = u16::from_be_bytes([*jpeg.get(pos + 2)?, *jpeg.get(pos + 3)?]) as usize;
        if seg_len < 2 {
            break;
        }
        if matches!(
            marker,
            0xC0 | 0xC1 | 0xC2 | 0xC3 | 0xC5 | 0xC6 | 0xC7 | 0xC9 | 0xCA | 0xCB | 0xCD | 0xCE | 0xCF
        ) && seg_len >= 7
            && pos + 9 <= jpeg.len()
        {
            let h = u16::from_be_bytes([jpeg[pos + 5], jpeg[pos + 6]]) as u32;
            let w = u16::from_be_bytes([jpeg[pos + 7], jpeg[pos + 8]]) as u32;
            if w > 0 && h > 0 {
                return Some((w, h));
            }
        }
        pos = pos.saturating_add(2 + seg_len);
    }
    None
}

/// 在大块缓冲中扫描并验证完整合法 `FF D8 ... SOS ... FF D9` JPEG 流，选出像素总量最大的一张
pub fn carve_highest_res_jpeg(buf: &[u8]) -> Option<(u64, Vec<u8>)> {
    if buf.len() < 128 {
        return None;
    }
    let mut best: Option<(u64, usize, usize)> = None;
    let mut idx = 0usize;
    let mut soi_hits = 0usize;

    while idx + 4 < buf.len() && soi_hits < 64 {
        if buf[idx] == 0xFF && buf[idx + 1] == 0xD8 && buf[idx + 2] == 0xFF {
            soi_hits += 1;
            if let Some((end_pos, pixels)) = probe_carved_jpeg(buf, idx) {
                if best
                    .as_ref()
                    .is_none_or(|(best_px, s, e)| pixels > *best_px || (pixels == *best_px && (end_pos - idx) > (e - s)))
                {
                    best = Some((pixels, idx, end_pos));
                }
            }
        }
        idx += 1;
    }

    best.map(|(px, s, e)| (px, buf[s..e].to_vec()))
}

fn probe_carved_jpeg(buf: &[u8], start: usize) -> Option<(usize, u64)> {
    let mut pos = start + 2;
    let mut pixels = 0u64;
    let mut saw_sos = false;

    while pos + 2 <= buf.len() {
        if !saw_sos {
            if buf[pos] != 0xFF {
                return None;
            }
            while pos + 1 < buf.len() && buf[pos + 1] == 0xFF {
                pos += 1;
            }
            let marker = *buf.get(pos + 1)?;
            if marker == 0xD9 {
                return if pixels > 0 { Some((pos + 2, pixels)) } else { None };
            }
            if matches!(marker, 0x01 | 0xD0..=0xD8) {
                pos += 2;
                continue;
            }
            let seg_len = u16::from_be_bytes([*buf.get(pos + 2)?, *buf.get(pos + 3)?]) as usize;
            if seg_len < 2 || pos + 2 + seg_len > buf.len() {
                return None;
            }
            if matches!(
                marker,
                0xC0 | 0xC1 | 0xC2 | 0xC3 | 0xC5 | 0xC6 | 0xC7 | 0xC9 | 0xCA | 0xCB | 0xCD | 0xCE | 0xCF
            ) && seg_len >= 7
            {
                let h = u16::from_be_bytes([buf[pos + 5], buf[pos + 6]]) as u64;
                let w = u16::from_be_bytes([buf[pos + 7], buf[pos + 8]]) as u64;
                pixels = w.saturating_mul(h);
            }
            if marker == 0xDA {
                saw_sos = true;
            }
            pos += 2 + seg_len;
        } else {
            // 扫描 SOS 熵编码区直到 FF D9（允许 FF 00 与 FF D0..D7 复位标记）
            if buf[pos] != 0xFF {
                pos += 1;
                continue;
            }
            let next = *buf.get(pos + 1)?;
            if next == 0x00 || matches!(next, 0xD0..=0xD7 | 0xFF) {
                pos += 2;
                continue;
            }
            if next == 0xD9 {
                return if pixels > 0 { Some((pos + 2, pixels)) } else { None };
            }
            return None;
        }
    }
    None
}

/// 解析相机直出 JPEG 的 APP2 `MPF\0` (Multi-Picture Format) 段，提取内嵌高清预览图区间
pub fn find_jpeg_mpf_preview(
    header_bytes: &[u8],
    total_file_size: Option<u64>,
) -> Option<EmbeddedJpegSpan> {
    if header_bytes.len() < 16 || header_bytes[0] != 0xFF || header_bytes[1] != 0xD8 {
        return None;
    }

    let mut pos = 2usize;
    while pos + 4 <= header_bytes.len() {
        if header_bytes[pos] != 0xFF {
            pos += 1;
            continue;
        }
        while pos + 1 < header_bytes.len() && header_bytes[pos + 1] == 0xFF {
            pos += 1;
        }
        let Some(&marker) = header_bytes.get(pos + 1) else {
            break;
        };
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        if matches!(marker, 0x01 | 0xD0..=0xD8) {
            pos += 2;
            continue;
        }

        let seg_len = u16::from_be_bytes([
            *header_bytes.get(pos + 2)?,
            *header_bytes.get(pos + 3)?,
        ]) as usize;
        if seg_len < 2 {
            break;
        }
        let payload_start = pos + 4;
        let next_pos = pos + 2 + seg_len;
        if next_pos > header_bytes.len() {
            break;
        }

        if marker == 0xE2
            && payload_start + 12 <= next_pos
            && &header_bytes[payload_start..payload_start + 4] == b"MPF\x00"
        {
            let mp_base = payload_start + 4;
            if let Some(span) = parse_mpf_header(header_bytes, mp_base, next_pos, total_file_size) {
                return Some(span);
            }
        }

        pos = next_pos;
    }

    None
}

fn parse_mpf_header(
    buf: &[u8],
    mp_base: usize,
    seg_end: usize,
    total_file_size: Option<u64>,
) -> Option<EmbeddedJpegSpan> {
    if mp_base + 8 > seg_end {
        return None;
    }
    let endian = match &buf[mp_base..mp_base + 4] {
        [b'I', b'I', 0x2A, 0x00] => Endian::Little,
        [b'M', b'M', 0x00, 0x2A] => Endian::Big,
        _ => return None,
    };

    let ifd_rel = endian.u32(buf, mp_base + 4)? as usize;
    let ifd_abs = mp_base.checked_add(ifd_rel)?;
    if ifd_abs + 2 > seg_end {
        return None;
    }
    let count = endian.u16(buf, ifd_abs)? as usize;
    let entries_start = ifd_abs + 2;
    if entries_start + count * 12 > seg_end {
        return None;
    }

    let mut spans = Vec::new();
    for i in 0..count {
        let off = entries_start + i * 12;
        let tag = endian.u16(buf, off)?;
        if tag != TAG_MP_ENTRY {
            continue;
        }
        let byte_count = endian.u32(buf, off + 4)? as usize;
        let entry_rel = endian.u32(buf, off + 8)? as usize;
        let entry_abs = mp_base.checked_add(entry_rel)?;
        if entry_abs + byte_count > seg_end {
            continue;
        }

        let num_images = byte_count / 16;
        for idx in 0..num_images {
            let item_off = entry_abs + idx * 16;
            let img_size = endian.u32(buf, item_off + 4)? as u64;
            let img_rel_offset = endian.u32(buf, item_off + 8)? as u64;
            if img_rel_offset == 0 || img_size < 4096 {
                continue;
            }
            let abs_offset = (mp_base as u64).saturating_add(img_rel_offset);
            if is_valid_span(abs_offset, img_size, total_file_size) {
                spans.push(EmbeddedJpegSpan {
                    offset: abs_offset,
                    length: img_size,
                });
            }
        }
    }

    if let Some(hd) = spans
        .iter()
        .copied()
        .filter(|s| s.length >= HD_PREVIEW_MIN_BYTES)
        .min_by_key(|s| s.length)
    {
        return Some(hd);
    }
    spans.into_iter().max_by_key(|s| s.length)
}

/// 纯内存切片收集所有合法内嵌 JPEG 候选（向下兼容单切片 API）
pub fn collect_embedded_jpegs(
    header_bytes: &[u8],
    total_file_size: Option<u64>,
) -> Result<Vec<EmbeddedJpegSpan>> {
    if header_bytes.len() < 8 {
        return Err(NikonError::NoEmbeddedPreview);
    }

    let endian = match &header_bytes[0..4] {
        [b'I', b'I', 0x2A, 0x00] => Endian::Little,
        [b'M', b'M', 0x00, 0x2A] => Endian::Big,
        _ => return Err(NikonError::NoEmbeddedPreview),
    };

    let first_ifd = endian
        .u32(header_bytes, 4)
        .ok_or(NikonError::NoEmbeddedPreview)? as usize;

    let mut queue = vec![first_ifd];
    let mut visited = HashSet::new();
    let mut spans = Vec::new();
    let max_ifds = 64usize;

    while let Some(ifd_off) = queue.pop() {
        if visited.len() >= max_ifds || !visited.insert(ifd_off) {
            continue;
        }
        if ifd_off + 2 > header_bytes.len() {
            continue;
        }
        let Some(entry_count) = endian.u16(header_bytes, ifd_off) else {
            continue;
        };
        let entry_count = entry_count as usize;
        let entries_start = ifd_off + 2;
        let entries_end = entries_start.saturating_add(entry_count * 12);
        if entries_end + 4 > header_bytes.len() {
            continue;
        }

        let mut compression: Option<u32> = None;
        let mut jpeg_off: Option<u64> = None;
        let mut jpeg_len: Option<u64> = None;
        let mut strip_off: Option<u64> = None;
        let mut strip_len: Option<u64> = None;

        for i in 0..entry_count {
            let off = entries_start + i * 12;
            let tag = endian.u16(header_bytes, off).unwrap_or(0);
            let field_type = endian.u16(header_bytes, off + 2).unwrap_or(0);
            let count = endian.u32(header_bytes, off + 4).unwrap_or(0);
            let raw_val_off = off + 8;

            match tag {
                TAG_COMPRESSION => {
                    compression = read_scalar_u32(endian, header_bytes, field_type, count, raw_val_off);
                }
                TAG_JPEG_INTERCHANGE_OFFSET => {
                    jpeg_off = read_scalar_u32(endian, header_bytes, field_type, count, raw_val_off)
                        .map(u64::from);
                }
                TAG_JPEG_INTERCHANGE_LENGTH => {
                    jpeg_len = read_scalar_u32(endian, header_bytes, field_type, count, raw_val_off)
                        .map(u64::from);
                }
                TAG_STRIP_OFFSETS if count == 1 => {
                    strip_off = read_scalar_u32(endian, header_bytes, field_type, count, raw_val_off)
                        .map(u64::from);
                }
                TAG_STRIP_BYTE_COUNTS if count == 1 => {
                    strip_len = read_scalar_u32(endian, header_bytes, field_type, count, raw_val_off)
                        .map(u64::from);
                }
                TAG_SUB_IFDS | TAG_EXIF_IFD => {
                    let sub_offsets =
                        read_u32_list(endian, header_bytes, field_type, count, raw_val_off);
                    for sub in sub_offsets {
                        queue.push(sub as usize);
                    }
                }
                _ => {}
            }
        }

        if let (Some(o), Some(l)) = (jpeg_off, jpeg_len) {
            if is_valid_span(o, l, total_file_size) {
                spans.push(EmbeddedJpegSpan {
                    offset: o,
                    length: l,
                });
            }
        }

        if let (Some(o), Some(l)) = (strip_off, strip_len) {
            let looks_like_jpeg = matches!(compression, Some(6 | 7));
            if looks_like_jpeg && is_valid_span(o, l, total_file_size) {
                spans.push(EmbeddedJpegSpan {
                    offset: o,
                    length: l,
                });
            }
        }

        if let Some(next_ifd) = endian.u32(header_bytes, entries_end) {
            if next_ifd != 0 {
                queue.push(next_ifd as usize);
            }
        }
    }

    Ok(spans)
}

fn is_valid_span(offset: u64, length: u64, total_file_size: Option<u64>) -> bool {
    if offset < 8 || length < 512 {
        return false;
    }
    match total_file_size {
        Some(total) => offset.saturating_add(length) <= total,
        None => true,
    }
}

fn read_scalar_u32(
    endian: Endian,
    buf: &[u8],
    field_type: u16,
    count: u32,
    val_offset: usize,
) -> Option<u32> {
    if count != 1 {
        return None;
    }
    match field_type {
        3 => endian.u16(buf, val_offset).map(u32::from),
        4 | 13 => endian.u32(buf, val_offset),
        _ => None,
    }
}

fn read_u32_list(
    endian: Endian,
    buf: &[u8],
    field_type: u16,
    count: u32,
    val_offset: usize,
) -> Vec<u32> {
    if !matches!(field_type, 4 | 13) || count == 0 || count > 32 {
        return Vec::new();
    }
    if count == 1 {
        return endian.u32(buf, val_offset).into_iter().collect();
    }
    let Some(ptr) = endian.u32(buf, val_offset) else {
        return Vec::new();
    };
    let start = ptr as usize;
    let mut out = Vec::with_capacity(count as usize);
    for i in 0..(count as usize) {
        if let Some(v) = endian.u32(buf, start + i * 4) {
            out.push(v);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_ifd_entry(buf: &mut Vec<u8>, tag: u16, field_type: u16, count: u32, val: u32) {
        buf.extend_from_slice(&tag.to_le_bytes());
        buf.extend_from_slice(&field_type.to_le_bytes());
        buf.extend_from_slice(&count.to_le_bytes());
        if field_type == 3 && count == 1 {
            buf.extend_from_slice(&(val as u16).to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes());
        } else {
            buf.extend_from_slice(&val.to_le_bytes());
        }
    }

    fn make_valid_jpeg(width: u16, height: u16, pad_bytes: usize) -> Vec<u8> {
        let mut jpg = Vec::new();
        jpg.extend_from_slice(&[0xFF, 0xD8]);
        // SOF0
        jpg.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x0B, 0x08]);
        jpg.extend_from_slice(&height.to_be_bytes());
        jpg.extend_from_slice(&width.to_be_bytes());
        jpg.extend_from_slice(&[0x01, 0x01, 0x11, 0x00]);
        // SOS
        jpg.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00]);
        jpg.resize(jpg.len() + pad_bytes, 0x42);
        jpg.extend_from_slice(&[0xFF, 0xD9]);
        jpg
    }

    #[test]
    fn on_demand_reader_follows_far_subifd_past_64kb() {
        // 模拟一台把高清 SubIFD 放在 140KB 之后的相机 NEF，同时 IFD0 仅放 160x120 糊图：
        // 验证按需提取跳过 160x120，拿到 1620x1080 大图！
        let mut nef = vec![0u8; 300_000];
        nef[0..4].copy_from_slice(&[b'I', b'I', 0x2A, 0x00]);
        nef[4..8].copy_from_slice(&8u32.to_le_bytes());

        let small_jpg = make_valid_jpeg(160, 120, 2000);
        let big_jpg = make_valid_jpeg(1620, 1080, 130_000);

        let mut ifd0 = Vec::new();
        ifd0.extend_from_slice(&3u16.to_le_bytes());
        push_ifd_entry(&mut ifd0, TAG_SUB_IFDS, 13, 1, 140_000);
        push_ifd_entry(&mut ifd0, TAG_JPEG_INTERCHANGE_OFFSET, 4, 1, 2000);
        push_ifd_entry(&mut ifd0, TAG_JPEG_INTERCHANGE_LENGTH, 4, 1, small_jpg.len() as u32);
        ifd0.extend_from_slice(&0u32.to_le_bytes());
        nef[8..8 + ifd0.len()].copy_from_slice(&ifd0);
        nef[2000..2000 + small_jpg.len()].copy_from_slice(&small_jpg);

        let mut far_sub = Vec::new();
        far_sub.extend_from_slice(&2u16.to_le_bytes());
        push_ifd_entry(&mut far_sub, TAG_JPEG_INTERCHANGE_OFFSET, 4, 1, 150_000);
        push_ifd_entry(&mut far_sub, TAG_JPEG_INTERCHANGE_LENGTH, 4, 1, big_jpg.len() as u32);
        far_sub.extend_from_slice(&0u32.to_le_bytes());
        nef[140_000..140_000 + far_sub.len()].copy_from_slice(&far_sub);
        nef[150_000..150_000 + big_jpg.len()].copy_from_slice(&big_jpg);

        let extracted = extract_nef_preview_on_demand(Some(nef.len() as u64), false, |off, len| {
            let s = (off as usize).min(nef.len());
            let e = s.saturating_add(len).min(nef.len());
            Ok(nef[s..e].to_vec())
        })
        .unwrap();

        assert_eq!(parse_jpeg_dimensions(&extracted), Some((1620, 1080)));
        assert_eq!(extracted, big_jpg);
    }

    #[test]
    fn distinguishes_hd_thumbnail_and_largest_subifd_preview() {
        let mut buf = vec![0u8; 512];
        buf[0..4].copy_from_slice(&[b'I', b'I', 0x2A, 0x00]);
        buf[4..8].copy_from_slice(&8u32.to_le_bytes());

        buf[100..104].copy_from_slice(&180u32.to_le_bytes());
        buf[104..108].copy_from_slice(&260u32.to_le_bytes());

        let mut ifd0 = Vec::new();
        ifd0.extend_from_slice(&3u16.to_le_bytes());
        push_ifd_entry(&mut ifd0, TAG_SUB_IFDS, 13, 2, 100);
        push_ifd_entry(&mut ifd0, TAG_JPEG_INTERCHANGE_OFFSET, 4, 1, 5000);
        push_ifd_entry(&mut ifd0, TAG_JPEG_INTERCHANGE_LENGTH, 4, 1, 8192);
        ifd0.extend_from_slice(&0u32.to_le_bytes());
        buf[8..8 + ifd0.len()].copy_from_slice(&ifd0);

        let mut sub1 = Vec::new();
        sub1.extend_from_slice(&2u16.to_le_bytes());
        push_ifd_entry(&mut sub1, TAG_JPEG_INTERCHANGE_OFFSET, 4, 1, 20_000);
        push_ifd_entry(&mut sub1, TAG_JPEG_INTERCHANGE_LENGTH, 4, 1, 450_000);
        sub1.extend_from_slice(&0u32.to_le_bytes());
        buf[180..180 + sub1.len()].copy_from_slice(&sub1);

        let mut sub2 = Vec::new();
        sub2.extend_from_slice(&2u16.to_le_bytes());
        push_ifd_entry(&mut sub2, TAG_JPEG_INTERCHANGE_OFFSET, 4, 1, 600_000);
        push_ifd_entry(&mut sub2, TAG_JPEG_INTERCHANGE_LENGTH, 4, 1, 2_800_000);
        sub2.extend_from_slice(&0u32.to_le_bytes());
        buf[260..260 + sub2.len()].copy_from_slice(&sub2);

        assert_eq!(
            find_hd_thumbnail_embedded_jpeg(&buf, Some(10_000_000)).unwrap(),
            EmbeddedJpegSpan {
                offset: 20_000,
                length: 450_000
            }
        );
        assert_eq!(
            find_largest_embedded_jpeg(&buf, Some(10_000_000)).unwrap(),
            EmbeddedJpegSpan {
                offset: 600_000,
                length: 2_800_000
            }
        );
    }

    #[test]
    fn extracts_jpeg_app2_mpf_preview_span() {
        let mut mp_payload = Vec::new();
        mp_payload.extend_from_slice(b"MPF\x00");
        let mp_base = mp_payload.len();
        mp_payload.extend_from_slice(&[b'I', b'I', 0x2A, 0x00]);
        mp_payload.extend_from_slice(&8u32.to_le_bytes());

        mp_payload.extend_from_slice(&1u16.to_le_bytes());
        push_ifd_entry(&mut mp_payload, TAG_MP_ENTRY, 7, 32, 26);
        mp_payload.extend_from_slice(&0u32.to_le_bytes());
        assert_eq!(mp_payload.len() - mp_base, 26);

        mp_payload.extend_from_slice(&0x0003_0000u32.to_le_bytes());
        mp_payload.extend_from_slice(&3_500_000u32.to_le_bytes());
        mp_payload.extend_from_slice(&0u32.to_le_bytes());
        mp_payload.extend_from_slice(&0u32.to_le_bytes());

        mp_payload.extend_from_slice(&0x0001_0002u32.to_le_bytes());
        mp_payload.extend_from_slice(&380_000u32.to_le_bytes());
        mp_payload.extend_from_slice(&3_500_000u32.to_le_bytes());
        mp_payload.extend_from_slice(&0u32.to_le_bytes());

        let mut jpeg = Vec::new();
        jpeg.extend_from_slice(&[0xFF, 0xD8, 0xFF, 0xE2]);
        let seg_len = (mp_payload.len() + 2) as u16;
        jpeg.extend_from_slice(&seg_len.to_be_bytes());
        let expected_mp_base = jpeg.len() + 4;
        jpeg.extend_from_slice(&mp_payload);

        let span = find_jpeg_mpf_preview(&jpeg, Some(5_000_000)).unwrap();
        assert_eq!(
            span,
            EmbeddedJpegSpan {
                offset: expected_mp_base as u64 + 3_500_000,
                length: 380_000
            }
        );
    }
}
