//! 尼康优化校准 (.NP3 / Picture Control DataSet) 解析与 C1–C9 机身槽位转换模块
//!
//! 说明：
//! - 兼容经典 EXPEED 6 `.NP3` (`0300`) 与 EXPEED 7 Flexible Color `.NP3` (`0310`)；
//! - Z7 II (EXPEED 6) 通过 `0x90CC / 0x90CD / 0x90CE` 读写 `C1–C9`（槽位 ID `201..=209`），
//!   仅支持标准 36B 或含自定义曲线的 614B DataSet；遇到 Flexible Color 扩展参数时自动降级并附带提示。

use std::collections::HashMap;

use crate::error::{NikonError, Result};
use crate::wire::read_u16_le;

/// 机身自定义优化校准槽位起始 ID (`201 = C1` ... `209 = C9`)
pub const PC_SLOT_BASE: u32 = 201;
pub const PC_SLOT_COUNT: u8 = 9;

/// `0x90CC` 读出的单个机身 C1–C9 槽位状态
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PictureControlSlotInfo {
    /// 槽位序号 `1..=9`（对应 C1–C9）
    pub slot_index: u8,
    /// PTP 内部槽位 ID (`201..=209`)
    pub slot_id: u32,
    /// 是否为空槽位
    pub is_empty: bool,
    /// 相机端当前存储的预设名称
    pub name: String,
    /// 基础优化校准 ID（0 表示空）
    pub base_id: u16,
    /// 是否包含自定义曲线 (614 字节)
    pub has_custom_curve: bool,
}

/// 解析后的 `.NP3` 色彩方案（同时产出兼容机身写入的 DataSet 与 17³ 软件套色 3D LUT）
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedNp3Preset {
    /// 截断为 <=19 个可显示 ASCII 字符的机身槽位名称
    pub name: String,
    /// NP3 文件版本号（如 `0300` / `0310`）
    pub version: String,
    /// 映射后的基础优化校准 ID
    pub base_id: u16,
    /// 是否为 EXPEED 7 Flexible Color 文件（需要降级写入 EXPEED 6 机身）
    pub is_flexible_color: bool,
    /// 可直接通过 `0x90CD` 写入机身的 DataSet（36 字节或 614 字节）
    pub dataset: Vec<u8>,
    /// 提取出的参数摘要（用于 UI 展示与软件侧辅助预览）
    pub contrast: i8,
    pub brightness: i8,
    pub saturation: i8,
    pub hue: i8,
    pub sharpening: i8,
    pub clarity: i8,
    /// 由完整 NP3 参数（基础校准 + 0x0002 曲线 + 0x1900~0x1E00 + 0x1F00 色彩混合器 + 0x2000 三向调色）生成的 17×17×17 RGB 3D LUT（长度 = 17³ * 3）
    pub lut17_rgb: Vec<f32>,
    /// 降级或裁剪警告列表
    pub warnings: Vec<String>,
}

/// 解析 Nikon `.NP3` 二进制文件并生成兼容 `0x90CD` 写入的标准 DataSet
pub fn parse_np3(bytes: &[u8]) -> Result<ParsedNp3Preset> {
    if bytes.len() < 4 || bytes.len() > 8 * 1024 * 1024 {
        return Err(NikonError::InvalidArgument(
            "NP3 文件大小无效（需在 4B ~ 8MB 之间）".into(),
        ));
    }
    if &bytes[0..4] != b"NCP\x00" {
        return Err(NikonError::InvalidArgument(
            "不是有效的尼康 NP3 文件（缺少 NCP\\0 文件头）".into(),
        ));
    }

    // 遍历大端 `[u32 tag][u32 len][payload]` TLV 块，直到 `tag == 0`
    let mut tags: HashMap<u32, &[u8]> = HashMap::new();
    let mut pos = 4usize;
    loop {
        if pos + 4 > bytes.len() {
            return Err(NikonError::Protocol("NP3 缺少结束标记或字段头不完整".into()));
        }
        let tag = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]);
        pos += 4;
        if tag == 0 {
            break;
        }
        if pos + 4 > bytes.len() {
            return Err(NikonError::Protocol("NP3 字段长度不完整".into()));
        }
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]) as usize;
        pos += 4;
        if pos.checked_add(len).is_none_or(|end| end > bytes.len()) {
            return Err(NikonError::Protocol("NP3 字段超出文件边界".into()));
        }
        if tags.contains_key(&tag) {
            return Err(NikonError::Protocol(format!("NP3 包含重复字段 0x{tag:X}")));
        }
        tags.insert(tag, &bytes[pos..pos + len]);
        pos += len;
    }

    // 经典 `.NCP` 格式 (Nikon Picture Control Utility v1: 仅含 tag 0x0001[36B] + 可选 0x0002[578B])
    if tags.contains_key(&0x0001) && !tags.contains_key(&0x0100) {
        return parse_classic_ncp_tags(&tags);
    }

    let ver_bytes = tags
        .get(&0x0100)
        .filter(|b| b.len() == 4)
        .ok_or_else(|| NikonError::InvalidArgument("NP3 缺少有效的 0x0100 版本字段".into()))?;
    let version = String::from_utf8_lossy(ver_bytes).to_string();
    if !matches!(version.as_str(), "0200" | "0300" | "0310" | "0320") {
        return Err(NikonError::InvalidArgument(format!(
            "不支持的 NP3 版本: {version}"
        )));
    }

    let name_bytes = tags
        .get(&0x0200)
        .filter(|b| !b.is_empty())
        .ok_or_else(|| NikonError::InvalidArgument("NP3 缺少 0x0200 名称字段".into()))?;
    let name_slice = &name_bytes[..name_bytes.len().min(20)];
    let raw_name = extract_ascii_name(name_slice);
    let mut warnings = Vec::new();
    let ascii_name: String = if raw_name.trim().is_empty() {
        warnings.push("NP3 原名称不含可显示 ASCII 字符，已自动命名为 CloudCustom 以便写入 Z7 II 机身".into());
        "CloudCustom".to_string()
    } else {
        raw_name.chars().take(19).collect()
    };

    let base_bytes = tags
        .get(&0x0300)
        .filter(|b| b.len() == 2)
        .ok_or_else(|| NikonError::InvalidArgument("NP3 缺少 0x0300 Base 字段".into()))?;
    let np3_base = u16::from_be_bytes([base_bytes[0], base_bytes[1]]);

    let ext_tags = [0x1A00u32, 0x1B00, 0x1C00, 0x1D00, 0x1F00, 0x2000];
    let has_flex_curves = tags
        .get(&0x1F00)
        .is_some_and(|b| !b.is_empty())
        || tags.get(&0x2000).is_some_and(|b| !b.is_empty());
    let is_flexible_color = version == "0310" || version == "0320" || has_flex_curves;
    let has_any_extended = ext_tags
        .iter()
        .any(|t| tags.get(t).is_some_and(|b| !b.is_empty()));

    if !raw_name.trim().is_empty() && ascii_name != raw_name {
        warnings.push(format!("机身名称仅支持前 19 个 ASCII 字符，已裁剪为：{ascii_name}"));
    }
    if is_flexible_color {
        warnings.push(
            "此预设为 EXPEED 7 灵活颜色 (Flexible Color)；写入 Z7 II 机身时将降级为基础曲线参数，高光/阴影/颜色混合器/色轮分级会在机内丢失（可在软件侧套色预览与导出中完整保留）。".into(),
        );
    } else if has_any_extended {
        warnings.push("NP3 包含部分扩展参数，写入 Z7 II DataSet 时已自动略过扩展块。".into());
    }

    let base_id = match map_np3_base_to_dataset(np3_base) {
        Some(id) => id,
        None => {
            let fallback = if is_flexible_color { 1 } else { 1 };
            let label = "Standard";
            warnings.push(format!(
                "NP3 Base 0x{np3_base:04X} 无直接对应，已按 {label} (Base={fallback}) 映射"
            ));
            fallback
        }
    };

    let curve_bytes = tags.get(&0x0002).filter(|b| b.len() == 578).copied();
    let total_len = 36 + curve_bytes.map_or(0, |c| c.len());
    let mut ds = vec![0u8; total_len];

    ds[0..2].copy_from_slice(&base_id.to_le_bytes());
    let ascii_bytes = ascii_name.as_bytes();
    let copy_n = ascii_bytes.len().min(19);
    ds[2..2 + copy_n].copy_from_slice(&ascii_bytes[..copy_n]);

    let quick_adj = (read_np3_signed_opt(&tags, 0x1500, true).unwrap_or(0) + 10).clamp(0, 100);
    // DataSet 第 24 字节硬件校验区间严格为 -2..=2（超出会被 Z7 II 固件拒收）
    let sharpening = read_np3_signed_opt(&tags, 0x1400, true)
        .unwrap_or(0)
        .clamp(-2, 2) as i8;
    let mid_sharp = read_np3_signed_opt(&tags, 0x0600, true)
        .unwrap_or(0)
        .clamp(-12, 36) as i8;
    let clarity = read_np3_signed_opt(&tags, 0x1600, true)
        .unwrap_or(0)
        .clamp(-20, 20) as i8;
    let clarity2 = read_np3_signed_opt(&tags, 0x0700, true)
        .unwrap_or(0)
        .clamp(-20, 20) as i8;

    // 0310 Flexible Color 中 0x0800/0x0A00 常为 [0xFF, 0x04] 占位，必须回退读取 0x1900/0x1E00！
    let raw_contrast_opt = read_np3_signed_opt(&tags, 0x0800, true);
    let flex_contrast_opt = read_np3_signed_opt(&tags, 0x1900, true);
    let (raw_contrast, contrast_is_100_scale) = if let Some(v) = raw_contrast_opt {
        (v, false)
    } else if let Some(v) = flex_contrast_opt {
        (v, true)
    } else {
        (0, is_flexible_color)
    };
    let contrast = (if contrast_is_100_scale {
        ((raw_contrast as f64) * 12.0 / 100.0).round() as i32
    } else {
        raw_contrast
    })
    .clamp(-12, 12) as i8;

    let brightness_raw = read_np3_signed_opt(&tags, 0x0900, true).unwrap_or(0);
    let brightness = brightness_raw.clamp(-6, 6) as i8;

    let raw_sat_opt = read_np3_signed_opt(&tags, 0x0A00, true);
    let flex_sat_opt = read_np3_signed_opt(&tags, 0x1E00, true);
    let (raw_sat, sat_is_100_scale) = if let Some(v) = raw_sat_opt {
        (v, false)
    } else if let Some(v) = flex_sat_opt {
        (v, true)
    } else {
        (0, is_flexible_color)
    };
    let saturation = (if sat_is_100_scale {
        ((raw_sat as f64) * 12.0 / 100.0).round() as i32
    } else {
        raw_sat
    })
    .clamp(-12, 12) as i8;

    let hue_raw = read_np3_signed_opt(&tags, 0x0B00, true).unwrap_or(0);
    let hue = hue_raw.clamp(-12, 12) as i8;
    let filter_fx = read_np3_signed_opt(&tags, 0x0C00, true).unwrap_or(0).clamp(0, 4) as u8;
    let toning = read_np3_signed_opt(&tags, 0x0D00, true).unwrap_or(0).clamp(0, 8) as u8;
    let toning_sat = read_np3_signed_opt(&tags, 0x0E00, true).unwrap_or(0).clamp(0, 28) as u8;

    ds[22] = quick_adj as u8;
    ds[24] = sharpening as u8;
    ds[25] = mid_sharp as u8;
    ds[26] = clarity as u8;
    ds[27] = clarity2 as u8;
    ds[28] = contrast as u8;
    ds[29] = brightness as u8;
    ds[30] = saturation as u8;
    ds[31] = hue as u8;
    ds[32] = filter_fx;
    ds[33] = toning;
    ds[34] = toning_sat;

    if let Some(curve) = curve_bytes {
        ds[35] = 1;
        ds[36..36 + curve.len()].copy_from_slice(curve);
    }

    let flex_params = Np3ColorParams {
        base_id,
        curve_578: curve_bytes,
        contrast_norm: if contrast_is_100_scale {
            (raw_contrast as f32) / 100.0
        } else {
            (raw_contrast as f32) / 12.0
        },
        highlights_norm: read_np3_signed_opt(&tags, 0x1A00, true).unwrap_or(0) as f32 / 100.0,
        shadows_norm: read_np3_signed_opt(&tags, 0x1B00, true).unwrap_or(0) as f32 / 100.0,
        whites_norm: read_np3_signed_opt(&tags, 0x1C00, true).unwrap_or(0) as f32 / 100.0,
        blacks_norm: read_np3_signed_opt(&tags, 0x1D00, true).unwrap_or(0) as f32 / 100.0,
        brightness_norm: (brightness_raw as f32) / 6.0,
        saturation_norm: if sat_is_100_scale {
            (raw_sat as f32) / 100.0
        } else {
            (raw_sat as f32) / 12.0
        },
        hue_deg: (hue_raw as f32) * 1.5,
        toning,
        toning_sat,
        color_blender: tags.get(&0x1F00).copied(),
        color_grading: tags.get(&0x2000).copied(),
    };
    let lut17_rgb = synthesize_np3_lut17(&flex_params);

    Ok(ParsedNp3Preset {
        name: ascii_name,
        version,
        base_id,
        is_flexible_color,
        dataset: ds,
        contrast,
        brightness,
        saturation,
        hue,
        sharpening,
        clarity,
        lut17_rgb,
        warnings,
    })
}

/// 构造经典 36 字节优化校准 DataSet（用于无外部 NP3 文件时的内置 Z7 II 直写风格预设）
pub fn build_builtin_pc_dataset(
    name: &str,
    base_id: u16,
    sharpening: i8,
    clarity: i8,
    contrast: i8,
    brightness: i8,
    saturation: i8,
    hue: i8,
) -> Vec<u8> {
    let mut ds = vec![0u8; 36];
    ds[0..2].copy_from_slice(&base_id.to_le_bytes());
    let clean: String = name.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').take(19).collect();
    let nb = clean.as_bytes();
    ds[2..2 + nb.len()].copy_from_slice(nb);
    ds[22] = 10; // 默认 QuickAdjust 居中
    ds[24] = sharpening.clamp(-2, 2) as u8;
    ds[26] = clarity.clamp(-20, 20) as u8;
    ds[28] = contrast.clamp(-12, 12) as u8;
    ds[29] = brightness.clamp(-6, 6) as u8;
    ds[30] = saturation.clamp(-12, 12) as u8;
    ds[31] = hue.clamp(-12, 12) as u8;
    ds
}

/// 解析相机 `0x90CC` 返回的槽位 DataSet（36B 或 614B）
pub fn parse_slot_dataset(slot_index: u8, slot_id: u32, data: &[u8]) -> Result<PictureControlSlotInfo> {
    if data.len() != 36 && data.len() != 614 {
        return Err(NikonError::Protocol(format!(
            "槽位 C{slot_index} 返回 DataSet 长度无效: {}",
            data.len()
        )));
    }
    let base_id = read_u16_le(data, 0)?;
    let is_empty = base_id == 0;
    let raw_name = extract_ascii_name(&data[2..22]);
    let name = if is_empty {
        "（空槽位）".into()
    } else if raw_name.is_empty() {
        format!("自定义 Base={base_id}")
    } else {
        raw_name
    };

    Ok(PictureControlSlotInfo {
        slot_index,
        slot_id,
        is_empty,
        name,
        base_id,
        has_custom_curve: data.len() == 614 && data[35] == 1,
    })
}

fn parse_classic_ncp_tags(tags: &HashMap<u32, &[u8]>) -> Result<ParsedNp3Preset> {
    let hdr = tags
        .get(&0x0001)
        .filter(|b| b.len() >= 26)
        .ok_or_else(|| NikonError::InvalidArgument("NCP 缺少有效的 0x0001 主体字段".into()))?;
    let version = String::from_utf8_lossy(&hdr[0..4]).to_string();
    let raw_name = extract_ascii_name(&hdr[4..24]);
    let mut warnings = Vec::new();
    let ascii_name: String = if raw_name.trim().is_empty() {
        warnings.push("NCP 原名称不含可显示 ASCII 字符，已命名为 CloudCustom".into());
        "CloudCustom".to_string()
    } else {
        raw_name.chars().take(19).collect()
    };
    let np3_base = u16::from_be_bytes([hdr[24], hdr[25]]);
    let base_id = map_np3_base_to_dataset(np3_base).unwrap_or(1);

    let read_ncp_byte = |idx: usize| -> i32 {
        if idx >= hdr.len() {
            return 0;
        }
        let b = hdr[idx];
        if b == 1 || b == 0xFF {
            0
        } else {
            (b as i32) - 128
        }
    };

    let sharpening = read_ncp_byte(28).clamp(-2, 2) as i8;
    let contrast = read_ncp_byte(29).clamp(-12, 12) as i8;
    let brightness = read_ncp_byte(30).clamp(-6, 6) as i8;
    let saturation = read_ncp_byte(31).clamp(-12, 12) as i8;
    let hue = read_ncp_byte(32).clamp(-12, 12) as i8;

    let curve_bytes = tags.get(&0x0002).filter(|b| b.len() == 578).copied();
    let mut ds = vec![0u8; 36 + curve_bytes.map_or(0, |c| c.len())];
    ds[0..2].copy_from_slice(&base_id.to_le_bytes());
    let nb = ascii_name.as_bytes();
    let copy_n = nb.len().min(19);
    ds[2..2 + copy_n].copy_from_slice(&nb[..copy_n]);
    ds[22] = 10;
    ds[24] = sharpening as u8;
    ds[28] = contrast as u8;
    ds[29] = brightness as u8;
    ds[30] = saturation as u8;
    ds[31] = hue as u8;
    if let Some(curve) = curve_bytes {
        ds[35] = 1;
        ds[36..36 + curve.len()].copy_from_slice(curve);
    }

    let lut17_rgb = synthesize_np3_lut17(&Np3ColorParams {
        base_id,
        curve_578: curve_bytes,
        contrast_norm: (contrast as f32) / 12.0,
        highlights_norm: 0.0,
        shadows_norm: 0.0,
        whites_norm: 0.0,
        blacks_norm: 0.0,
        brightness_norm: (brightness as f32) / 6.0,
        saturation_norm: (saturation as f32) / 12.0,
        hue_deg: (hue as f32) * 1.5,
        toning: 0,
        toning_sat: 0,
        color_blender: None,
        color_grading: None,
    });

    Ok(ParsedNp3Preset {
        name: ascii_name,
        version,
        base_id,
        is_flexible_color: false,
        dataset: ds,
        contrast,
        brightness,
        saturation,
        hue,
        sharpening,
        clarity: 0,
        lut17_rgb,
        warnings,
    })
}

fn map_np3_base_to_dataset(np3_base: u16) -> Option<u16> {
    match np3_base {
        1 => Some(1),          // Standard
        0x0020 => Some(1),     // Flexible Color -> Standard 作为稳健底色
        0x03C2 => Some(2),     // Neutral
        0x00C3 => Some(3),     // Vivid
        0x064D => Some(4),     // Monochrome
        0x0654 => Some(4),     // Flat Monochrome -> Monochrome
        0x0655 => Some(4),     // Deep Tone Monochrome -> Monochrome
        20 => Some(5),         // Portrait
        0x0493 => Some(5),     // Rich Tone Portrait -> Portrait
        0x03D5 => Some(6),     // Landscape
        214 => Some(7),        // Flat
        // Creative Picture Controls 2049..=2068 -> 101..=120
        2049..=2068 => Some(np3_base - 1948),
        _ => None,
    }
}

fn read_np3_signed_opt(tags: &HashMap<u32, &[u8]>, tag: u32, check_special: bool) -> Option<i32> {
    let raw = tags.get(&tag)?;
    if raw.is_empty() {
        return None;
    }
    let b = raw[0];
    if check_special && (b == 0xFF || (b == 1 && raw.get(1).copied().unwrap_or(1) == 1) || b == 1) {
        return None;
    }
    Some((b as i32) - 128)
}

struct Np3ColorParams<'a> {
    base_id: u16,
    curve_578: Option<&'a [u8]>,
    contrast_norm: f32,
    highlights_norm: f32,
    shadows_norm: f32,
    whites_norm: f32,
    blacks_norm: f32,
    brightness_norm: f32,
    saturation_norm: f32,
    hue_deg: f32,
    toning: u8,
    toning_sat: u8,
    color_blender: Option<&'a [u8]>,
    color_grading: Option<&'a [u8]>,
}

/// 将完整 `.NP3`/`.NCP` 参数与自定义曲线/色彩混合器/三向调色合成为 17³ RGB 3D LUT（R 最快，B 最慢）
fn synthesize_np3_lut17(p: &Np3ColorParams<'_>) -> Vec<f32> {
    const DIM: usize = 17;
    let mut out = Vec::with_capacity(DIM * DIM * DIM * 3);
    let denom = (DIM - 1) as f32;

    for b_idx in 0..DIM {
        let b0 = b_idx as f32 / denom;
        for g_idx in 0..DIM {
            let g0 = g_idx as f32 / denom;
            for r_idx in 0..DIM {
                let r0 = r_idx as f32 / denom;
                let (mut r, mut g, mut b) = (r0, g0, b0);

                // 1. 基础 Picture Control 性格映射
                match p.base_id {
                    3 => {
                        // Vivid
                        r = s_curve(r, 0.14);
                        g = s_curve(g, 0.14);
                        b = s_curve(b, 0.14);
                        let lum = 0.299 * r + 0.587 * g + 0.114 * b;
                        r = lerp(lum, r, 1.18);
                        g = lerp(lum, g, 1.18);
                        b = lerp(lum, b, 1.18);
                    }
                    2 | 7 => {
                        // Neutral / Flat
                        r = lerp(r, r.powf(0.95), 0.15);
                        g = lerp(g, g.powf(0.95), 0.15);
                        b = lerp(b, b.powf(0.95), 0.15);
                    }
                    5 => {
                        // Portrait
                        let lum = 0.299 * r + 0.587 * g + 0.114 * b;
                        r = lerp(lum, r, 0.94);
                        g = lerp(lum, g, 0.94);
                        b = lerp(lum, b, 0.92);
                    }
                    6 => {
                        // Landscape
                        let lum = 0.299 * r + 0.587 * g + 0.114 * b;
                        r = lerp(lum, r, 1.06);
                        g = lerp(lum, g, 1.14);
                        b = lerp(lum, b, 1.16);
                    }
                    _ => {}
                }

                // 2. 0x0002 256 级 16-bit 尼康自定义色调曲线（保持颜色比率避免偏色过重）
                if let Some(curve) = p.curve_578 {
                    let lum = (0.299 * r + 0.587 * g + 0.114 * b).clamp(0.0, 1.0);
                    let curved_lum = sample_nikon_curve_578(curve, lum);
                    if lum > 1e-4 {
                        let ratio = (curved_lum / lum).clamp(0.25, 2.8);
                        r = lerp(sample_nikon_curve_578(curve, r), (r * ratio).clamp(0.0, 1.0), 0.55);
                        g = lerp(sample_nikon_curve_578(curve, g), (g * ratio).clamp(0.0, 1.0), 0.55);
                        b = lerp(sample_nikon_curve_578(curve, b), (b * ratio).clamp(0.0, 1.0), 0.55);
                    } else {
                        let v = sample_nikon_curve_578(curve, 0.0);
                        r = v;
                        g = v;
                        b = v;
                    }
                }

                // 3. 全局反差 / 高光 / 阴影 / 白色 / 黑色 / 亮度 / 饱和度
                if p.contrast_norm.abs() > 0.01 {
                    let c = p.contrast_norm.clamp(-1.0, 1.0);
                    if c > 0.0 {
                        r = s_curve(r, c * 0.45);
                        g = s_curve(g, c * 0.45);
                        b = s_curve(b, c * 0.45);
                    } else {
                        r = lerp(r, 0.5 + (r - 0.5) * (1.0 + c * 0.35), 1.0);
                        g = lerp(g, 0.5 + (g - 0.5) * (1.0 + c * 0.35), 1.0);
                        b = lerp(b, 0.5 + (b - 0.5) * (1.0 + c * 0.35), 1.0);
                    }
                }

                let mut lum = (0.299 * r + 0.587 * g + 0.114 * b).clamp(0.0, 1.0);
                let hi_mask = ((lum - 0.45) / 0.55).clamp(0.0, 1.0);
                let sh_mask = ((0.55 - lum) / 0.55).clamp(0.0, 1.0);
                let w_mask = ((lum - 0.72) / 0.28).clamp(0.0, 1.0);
                let k_mask = ((0.25 - lum) / 0.25).clamp(0.0, 1.0);

                let tone_delta = p.highlights_norm * 0.18 * hi_mask
                    + p.shadows_norm * 0.18 * sh_mask
                    + p.whites_norm * 0.12 * w_mask
                    + p.blacks_norm * 0.12 * k_mask
                    + p.brightness_norm * 0.08 * (1.0 - (lum - 0.5).abs());
                r = (r + tone_delta).clamp(0.0, 1.0);
                g = (g + tone_delta).clamp(0.0, 1.0);
                b = (b + tone_delta).clamp(0.0, 1.0);

                if p.saturation_norm.abs() > 0.01 {
                    let sat_scale = (1.0 + p.saturation_norm.clamp(-1.0, 1.0) * 0.75).max(0.0);
                    lum = 0.299 * r + 0.587 * g + 0.114 * b;
                    r = lerp(lum, r, sat_scale).clamp(0.0, 1.0);
                    g = lerp(lum, g, sat_scale).clamp(0.0, 1.0);
                    b = lerp(lum, b, sat_scale).clamp(0.0, 1.0);
                }

                // 4. 0x1F00 色彩混合器 (8 色相通道: 红/橙/黄/绿/青/蓝/紫/品红 的 色相/彩度/明度)
                if let Some(cb) = p.color_blender {
                    if cb.len() >= 24 {
                        let (mut h, mut s, mut l) = rgb_to_hsl(r, g, b);
                        if s > 0.02 {
                            const CENTERS: [f32; 8] = [0.0, 30.0, 60.0, 120.0, 180.0, 240.0, 275.0, 315.0];
                            let mut dh = 0.0f32;
                            let mut dc = 0.0f32;
                            let mut dl = 0.0f32;
                            let mut w_sum = 0.0f32;
                            for ch in 0..8 {
                                let dist = angular_dist_deg(h, CENTERS[ch]);
                                let w = (1.0 - dist / 48.0).max(0.0);
                                if w > 0.0 {
                                    let hue_v = (cb[ch * 3] as f32 - 128.0) / 100.0;
                                    let chr_v = (cb[ch * 3 + 1] as f32 - 128.0) / 100.0;
                                    let bri_v = (cb[ch * 3 + 2] as f32 - 128.0) / 100.0;
                                    dh += w * hue_v * 32.0;
                                    dc += w * chr_v;
                                    dl += w * bri_v * 0.22;
                                    w_sum += w;
                                }
                            }
                            if w_sum > 0.0 {
                                let sat_gate = (s * 2.5).min(1.0);
                                h = (h + (dh / w_sum.max(1.0)) * sat_gate).rem_euclid(360.0);
                                s = (s * (1.0 + (dc / w_sum.max(1.0)) * 0.85)).clamp(0.0, 1.0);
                                l = (l + (dl / w_sum.max(1.0)) * sat_gate).clamp(0.0, 1.0);
                            }
                        }
                        if p.hue_deg.abs() > 0.1 {
                            h = (h + p.hue_deg).rem_euclid(360.0);
                        }
                        (r, g, b) = hsl_to_rgb(h, s, l);
                    }
                } else if p.hue_deg.abs() > 0.1 {
                    let (h, s, l) = rgb_to_hsl(r, g, b);
                    (r, g, b) = hsl_to_rgb((h + p.hue_deg).rem_euclid(360.0), s, l);
                }

                // 5. 0x2000 三向色彩分级 (高光/中间调/阴影 各自色相/彩度/亮度偏移)
                if let Some(cg) = p.color_grading {
                    if cg.len() >= 12 {
                        let lum_now = (0.299 * r + 0.587 * g + 0.114 * b).clamp(0.0, 1.0);
                        let blending = if cg.len() >= 17 {
                            ((cg[16] as f32 - 128.0 + 50.0) / 100.0).clamp(0.25, 1.25)
                        } else {
                            0.75
                        };
                        let w_hi = ((lum_now - 0.35) / 0.65).clamp(0.0, 1.0);
                        let w_sh = ((0.65 - lum_now) / 0.65).clamp(0.0, 1.0);
                        let w_mid = (1.0 - (lum_now - 0.5).abs() * 2.0).clamp(0.0, 1.0);
                        let weights = [w_hi, w_mid, w_sh];

                        for zone in 0..3 {
                            let base_off = zone * 4;
                            let hue_b = cg[base_off + 1];
                            let chr_b = cg[base_off + 2];
                            let bri_b = cg[base_off + 3];
                            let w = weights[zone];
                            if w <= 0.001 {
                                continue;
                            }
                            if hue_b > 0 && chr_b > 128 {
                                let hue_deg = (hue_b as f32 / 255.0) * 360.0;
                                let (tr, tg, tb) = hsl_to_rgb(hue_deg, 0.85, 0.5);
                                let strength = ((chr_b as f32 - 128.0) / 100.0).clamp(0.0, 1.0) * 0.42 * blending * w;
                                r = lerp(r, (r * 0.65 + tr * 0.45).clamp(0.0, 1.0), strength);
                                g = lerp(g, (g * 0.65 + tg * 0.45).clamp(0.0, 1.0), strength);
                                b = lerp(b, (b * 0.65 + tb * 0.45).clamp(0.0, 1.0), strength);
                            }
                            let bri_delta = ((bri_b as f32 - 128.0) / 100.0) * 0.14 * w;
                            r = (r + bri_delta).clamp(0.0, 1.0);
                            g = (g + bri_delta).clamp(0.0, 1.0);
                            b = (b + bri_delta).clamp(0.0, 1.0);
                        }
                    }
                }

                // 6. 黑白 Base (base_id == 4) 与单色色调 (toning)
                if p.base_id == 4 {
                    let y = (0.30 * r + 0.59 * g + 0.11 * b).clamp(0.0, 1.0);
                    let (tr, tg, tb) = match p.toning {
                        2 => (1.0, 0.94, 0.86), // Sepia
                        3 => (0.86, 0.93, 1.0), // Cyanotype
                        _ => (1.0, 1.0, 1.0),
                    };
                    let tone_mix = if p.toning >= 2 {
                        (p.toning_sat as f32 / 28.0).clamp(0.15, 0.6)
                    } else {
                        0.0
                    };
                    r = lerp(y, (y * tr).clamp(0.0, 1.0), tone_mix);
                    g = lerp(y, (y * tg).clamp(0.0, 1.0), tone_mix);
                    b = lerp(y, (y * tb).clamp(0.0, 1.0), tone_mix);
                }

                out.push(r.clamp(0.0, 1.0));
                out.push(g.clamp(0.0, 1.0));
                out.push(b.clamp(0.0, 1.0));
            }
        }
    }
    out
}

fn sample_nikon_curve_578(curve: &[u8], x: f32) -> f32 {
    if curve.len() < 578 {
        return x.clamp(0.0, 1.0);
    }
    let lut = &curve[66..578];
    let pos = x.clamp(0.0, 1.0) * 255.0;
    let i0 = (pos.floor() as usize).min(254);
    let i1 = i0 + 1;
    let frac = pos - (i0 as f32);
    let v0 = u16::from_be_bytes([lut[i0 * 2], lut[i0 * 2 + 1]]) as f32 / 32767.0;
    let v1 = u16::from_be_bytes([lut[i1 * 2], lut[i1 * 2 + 1]]) as f32 / 32767.0;
    lerp(v0, v1, frac).clamp(0.0, 1.0)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a * (1.0 - t) + b * t
}

fn s_curve(x: f32, strength: f32) -> f32 {
    let xc = x.clamp(0.0, 1.0);
    let smooth = xc * xc * (3.0 - 2.0 * xc);
    lerp(xc, smooth, strength).clamp(0.0, 1.0)
}

fn angular_dist_deg(a: f32, b: f32) -> f32 {
    let d = (a - b).abs() % 360.0;
    if d > 180.0 { 360.0 - d } else { d }
}

fn rgb_to_hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = 0.5 * (max + min);
    let d = max - min;
    if d < 1e-5 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 { d / (2.0 - max - min).max(1e-5) } else { d / (max + min).max(1e-5) };
    let mut h = if (max - r).abs() < 1e-5 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < 1e-5 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h *= 60.0;
    (h.rem_euclid(360.0), s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

fn hsl_to_rgb(h_deg: f32, s: f32, l: f32) -> (f32, f32, f32) {
    if s < 1e-5 {
        return (l, l, l);
    }
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let h = h_deg.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r1, g1, b1) = match h as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - 0.5 * c;
    ((r1 + m).clamp(0.0, 1.0), (g1 + m).clamp(0.0, 1.0), (b1 + m).clamp(0.0, 1.0))
}

fn extract_ascii_name(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    bytes[..end]
        .iter()
        .copied()
        .filter(|&b| (0x20..0x7F).contains(&b))
        .map(char::from)
        .collect::<String>()
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_tlv(dst: &mut Vec<u8>, tag: u32, payload: &[u8]) {
        dst.extend_from_slice(&tag.to_be_bytes());
        dst.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        dst.extend_from_slice(payload);
    }

    #[test]
    fn parses_classic_and_flexible_np3_into_valid_dataset() {
        let mut np3 = Vec::new();
        np3.extend_from_slice(b"NCP\x00");
        push_tlv(&mut np3, 0x0100, b"0310");
        let mut name = [0u8; 20];
        name[..11].copy_from_slice(b"CloudFilm01");
        push_tlv(&mut np3, 0x0200, &name);
        push_tlv(&mut np3, 0x0300, &0x00C3u16.to_be_bytes()); // Vivid -> 3
        push_tlv(&mut np3, 0x0800, &[128 + 5, 0]); // Contrast +5
        push_tlv(&mut np3, 0x0A00, &[128 + 10, 0]); // Saturation +10
        push_tlv(&mut np3, 0x1F00, &[1, 2, 3]); // Flexible Color ext
        np3.extend_from_slice(&0u32.to_be_bytes()); // End marker

        let parsed = parse_np3(&np3).unwrap();
        assert_eq!(parsed.name, "CloudFilm01");
        assert_eq!(parsed.base_id, 3);
        assert!(parsed.is_flexible_color);
        assert_eq!(parsed.dataset.len(), 36);
        assert_eq!(parsed.lut17_rgb.len(), 17 * 17 * 17 * 3);
        assert!(!parsed.warnings.is_empty());

        // 模拟真实 0310 Flexible Color: 0x0800/0x0A00 为 [0xFF, 0x04] 占位，实际参数在 0x1900/0x1E00/0x1F00
        let mut flex = Vec::new();
        flex.extend_from_slice(b"NCP\x00");
        push_tlv(&mut flex, 0x0100, b"0310");
        push_tlv(&mut flex, 0x0200, &name);
        push_tlv(&mut flex, 0x0300, &0x0020u16.to_be_bytes());
        push_tlv(&mut flex, 0x0800, &[0xFF, 0x04]);
        push_tlv(&mut flex, 0x0A00, &[0xFF, 0x04]);
        push_tlv(&mut flex, 0x1900, &[168, 1]); // +40 -> ~5
        push_tlv(&mut flex, 0x1E00, &[78, 1]);  // -50 -> ~-6
        push_tlv(&mut flex, 0x1F00, &[158, 178, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 128, 1, 1, 1, 0]);
        flex.extend_from_slice(&0u32.to_be_bytes());
        let flex_parsed = parse_np3(&flex).unwrap();
        assert_eq!(flex_parsed.contrast, 5);
        assert_eq!(flex_parsed.saturation, -6);
        assert_eq!(flex_parsed.dataset[28] as i8, 5);
        assert_eq!(flex_parsed.dataset[30] as i8, -6);
        // 确认 3D LUT 中间灰度/红色点有显著色彩偏移（非恒等 LUT）
        let red_mid_idx = (8 * 17 * 17 + 8 * 17 + 14) * 3;
        assert!((flex_parsed.lut17_rgb[red_mid_idx] - (14.0 / 16.0)).abs() > 0.03);

        let slot = parse_slot_dataset(1, 201, &parsed.dataset).unwrap();
        assert!(!slot.is_empty);
        assert_eq!(slot.name, "CloudFilm01");

        // Builtin Cloud Mono 会把越界的锐度 clamp 到硬件合法区间 [-2, 2]
        let mono_ds = build_builtin_pc_dataset("Cloud Mono", 4, 3, 2, 3, 0, 0, 0);
        assert_eq!(mono_ds[24] as i8, 2);
        let mono_slot = parse_slot_dataset(9, 209, &mono_ds).unwrap();
        assert_eq!(mono_slot.name, "Cloud Mono");
        assert_eq!(mono_slot.base_id, 4);
    }

    #[test]
    fn non_ascii_np3_name_falls_back_gracefully() {
        let mut np3 = Vec::new();
        np3.extend_from_slice(b"NCP\x00");
        push_tlv(&mut np3, 0x0100, b"0300");
        let mut name = [0u8; 20];
        let zh = "尼康云创".as_bytes();
        name[..zh.len()].copy_from_slice(zh);
        push_tlv(&mut np3, 0x0200, &name);
        push_tlv(&mut np3, 0x0300, &1u16.to_be_bytes());
        np3.extend_from_slice(&0u32.to_be_bytes());

        let parsed = parse_np3(&np3).unwrap();
        assert_eq!(parsed.name, "CloudCustom");
        assert!(!parsed.warnings.is_empty());
    }

    #[test]
    fn parses_classic_ncp_and_all_local_nikon_recipes() {
        // 构造经典 0x0001 NCP 数据包（类似 Kodak T-Max 400.NCP）
        let mut ncp = Vec::new();
        ncp.extend_from_slice(b"NCP\x00");
        let mut hdr = [0u8; 36];
        hdr[0..4].copy_from_slice(b"0100");
        hdr[4..19].copy_from_slice(b"Kodak T-Max 400");
        hdr[24..26].copy_from_slice(&0x064Du16.to_be_bytes());
        hdr[28] = 128 + 5; // 超过 2 应自动 clamp 到 2
        push_tlv(&mut ncp, 0x0001, &hdr);
        push_tlv(&mut ncp, 0x0002, &[0x49u8; 578]);
        ncp.extend_from_slice(&0u32.to_be_bytes());

        let parsed = parse_np3(&ncp).unwrap();
        assert_eq!(parsed.name, "Kodak T-Max 400");
        assert_eq!(parsed.base_id, 4);
        assert_eq!(parsed.sharpening, 2);
        assert_eq!(parsed.dataset.len(), 614);

        // 若本机已拉取 ~/Pictures/NikonRecipes，全量校验 279+ 个真实配方全部解析通过且参数合法
        if let Some(home) = std::env::var_os("HOME") {
            let root = std::path::PathBuf::from(home).join("Pictures/NikonRecipes");
            if root.is_dir() {
                let mut stack = vec![root];
                let mut checked = 0usize;
                while let Some(dir) = stack.pop() {
                    if let Ok(entries) = std::fs::read_dir(&dir) {
                        for ent in entries.flatten() {
                            let path = ent.path();
                            if path.is_dir() {
                                stack.push(path);
                            } else if path
                                .extension()
                                .and_then(|e| e.to_str())
                                .is_some_and(|e| e.eq_ignore_ascii_case("np3") || e.eq_ignore_ascii_case("ncp"))
                            {
                                let bytes = std::fs::read(&path).unwrap();
                                let res = parse_np3(&bytes)
                                    .unwrap_or_else(|e| panic!("解析失败 {}: {e}", path.display()));
                                assert!(res.dataset.len() == 36 || res.dataset.len() == 614);
                                assert_eq!(res.lut17_rgb.len(), 17 * 17 * 17 * 3);
                                let sharp = res.dataset[24] as i8;
                                assert!((-2..=2).contains(&sharp), "sharp={sharp} in {}", path.display());
                                let clarity = res.dataset[26] as i8;
                                assert!((-20..=20).contains(&clarity), "clarity={clarity} in {}", path.display());
                                let contrast = res.dataset[28] as i8;
                                assert!((-12..=12).contains(&contrast), "contrast={contrast} in {}", path.display());
                                let bright = res.dataset[29] as i8;
                                assert!((-6..=6).contains(&bright), "bright={bright} in {}", path.display());
                                let sat = res.dataset[30] as i8;
                                assert!((-12..=12).contains(&sat), "sat={sat} in {}", path.display());
                                let hue = res.dataset[31] as i8;
                                assert!((-12..=12).contains(&hue), "hue={hue} in {}", path.display());
                                checked += 1;
                            }
                        }
                    }
                }
                assert!(checked >= 270, "expected >= 270 recipes, got {checked}");
            }
        }
    }
}
