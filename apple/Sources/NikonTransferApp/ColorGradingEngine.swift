import AppKit
import CoreImage
import Foundation
import ImageIO
import simd
import UniformTypeIdentifiers

/// 色彩预设/3D LUT 数据模型
struct ColorPresetItem: Identifiable, Hashable, Sendable {
    let id: String
    let name: String
    let subtitle: String
    let cubeDimension: Int
    let cubeData: Data
    let isBuiltin: Bool

    static let original = ColorPresetItem(
        id: "builtin.original",
        name: "相机原图",
        subtitle: "不叠加软件调色",
        cubeDimension: 0,
        cubeData: Data(),
        isBuiltin: true
    )
}

enum CubeParseError: LocalizedError {
    case invalidHeader
    case invalidSize(Int)
    case sampleCountMismatch(expected: Int, actual: Int)
    case isNp3File

    var errorDescription: String? {
        switch self {
        case .invalidHeader:
            return "无法识别的 .cube 文件（缺少 LUT_3D_SIZE）"
        case let .invalidSize(sz):
            return "LUT_3D_SIZE 维度无效: \(sz)"
        case let .sampleCountMismatch(exp, act):
            return ".cube 采样点数量不匹配（期望 \(exp)，实际 \(act)）"
        case .isNp3File:
            return "这是尼康 .NP3 优化校准配方，请点击左侧「机身 C1–C9 -> 导入 .NP3 云创配方文件」进行导入"
        }
    }
}

/// GPU 加速 3D LUT 调色与 `.cube` 解析引擎（基于 CoreImage + Metal）
enum ColorGradingEngine {
    private static let srgbSpace = CGColorSpace(name: CGColorSpace.sRGB)!
    private static let ciContext: CIContext = {
        let opts: [CIContextOption: Any] = [
            .workingColorSpace: srgbSpace,
            .outputColorSpace: srgbSpace,
        ]
        return CIContext(options: opts)
    }()

    /// 内置 6 款无需导入即可直接使用的云创风 / 胶片风格 3D LUT 预设（17^3 三线性插值）
    static let builtinPresets: [ColorPresetItem] = [
        .original,
        buildPreset(
            id: "builtin.airy",
            name: "日系空气感",
            subtitle: "通透高光 · 清冷蓝绿 · 柔和肤色",
            dim: 17
        ) { r, g, b in
            let lift: Float = 0.055
            var rr = powf(r, 0.88) * 0.92 + lift * 0.85
            var gg = powf(g, 0.90) * 0.98 + lift * 1.15
            var bb = powf(b, 0.85) * 1.05 + lift * 1.45
            let lum = 0.299 * rr + 0.587 * gg + 0.114 * bb
            rr = mix(lum, rr, 0.78)
            gg = mix(lum, gg, 0.84)
            bb = mix(lum, bb, 0.94)
            return (sCurve(rr, 0.06), sCurve(gg, 0.08), sCurve(bb, 0.04))
        },
        buildPreset(
            id: "builtin.kodak_warm",
            name: "Kodak 暖阳胶片",
            subtitle: "琥珀高光 · 柔和暗部 · 黄金人像",
            dim: 17
        ) { r, g, b in
            let cr = sCurve(r, 0.26)
            let cg = sCurve(g, 0.22)
            let cb = sCurve(b, 0.18)
            let lum = 0.299 * cr + 0.587 * cg + 0.114 * cb
            let sh = max(0.0, 1.0 - lum * 1.5)
            let rr = min(1.0, cr * 1.10 + 0.04 - 0.015 * sh)
            let gg = min(1.0, cg * 1.01 + 0.02)
            let bb = max(0.0, cb * 0.78 + 0.04 * sh)
            let nLum = 0.299 * rr + 0.587 * gg + 0.114 * bb
            return (mix(nLum, rr, 1.16), mix(nLum, gg, 1.08), mix(nLum, bb, 0.88))
        },
        buildPreset(
            id: "builtin.classic_chrome",
            name: "经典负片",
            subtitle: "电影叙事感 · 内敛饱和 · 青蓝阴影",
            dim: 17
        ) { r, g, b in
            var rr = sCurve(r, 0.36)
            var gg = sCurve(g, 0.32)
            var bb = sCurve(b, 0.26)
            let lum = 0.299 * rr + 0.587 * gg + 0.114 * bb
            rr = mix(lum, rr, 0.68)
            gg = mix(lum, gg, 0.76)
            bb = mix(lum, bb, 0.82)
            let shadowWeight = max(0.0, 1.0 - lum * 1.6)
            let highWeight = max(0.0, (lum - 0.45) * 1.6)
            rr += 0.04 * highWeight - 0.04 * shadowWeight
            gg += 0.02 * highWeight + 0.01 * shadowWeight
            bb += 0.07 * shadowWeight - 0.04 * highWeight
            return (rr, gg, bb)
        },
        buildPreset(
            id: "builtin.teal_orange",
            name: "青橙电影感",
            subtitle: "冷调阴影 · 暖橙高光 · 夜景街拍",
            dim: 17
        ) { r, g, b in
            let lum = 0.299 * r + 0.587 * g + 0.114 * b
            let shadow = max(0.0, (0.58 - lum) / 0.58)
            let high = max(0.0, (lum - 0.35) / 0.65)
            let rr = sCurve(r * 0.96 + 0.16 * high - 0.12 * shadow, 0.32)
            let gg = sCurve(g * 0.98 + 0.04 * high + 0.04 * shadow, 0.28)
            let bb = sCurve(b * 0.96 - 0.17 * high + 0.18 * shadow, 0.30)
            let nLum = 0.299 * rr + 0.587 * gg + 0.114 * bb
            return (mix(nLum, rr, 1.15), mix(nLum, gg, 1.05), mix(nLum, bb, 1.15))
        },
        buildPreset(
            id: "builtin.rich_mono",
            name: "德味高反差黑白",
            subtitle: "硬朗反差 · 深邃黑位 · 银盐质感",
            dim: 17
        ) { r, g, b in
            // 轻微红滤镜响应：压暗蓝天，提亮肤色
            let mono = 0.36 * r + 0.54 * g + 0.10 * b
            let contrasted = sCurve(mono, 0.52)
            return (contrasted, contrasted * 0.995, contrasted * 0.985)
        },
        buildPreset(
            id: "builtin.cinestill_800t",
            name: "CineStill 800T",
            subtitle: "霓虹夜景 · 青绿底调 · 暖红高光",
            dim: 17
        ) { r, g, b in
            let lum = 0.299 * r + 0.587 * g + 0.114 * b
            let sh = max(0.0, (0.55 - lum) / 0.55)
            let hi = max(0.0, (lum - 0.50) / 0.50)
            let rr = sCurve(r * 0.88 + 0.20 * hi - 0.09 * sh, 0.28)
            let gg = sCurve(g * 0.99 + 0.02 * hi + 0.06 * sh, 0.24)
            let bb = sCurve(b * 1.06 - 0.08 * hi + 0.14 * sh, 0.22)
            return (rr, gg, bb)
        },
        buildPreset(
            id: "builtin.portra_400",
            name: "Portra 400",
            subtitle: "奶油肤色 · 温和粉调 · 柔和太阳感",
            dim: 17
        ) { r, g, b in
            let lift: Float = 0.038
            var rr = powf(r, 0.90) * 1.06 + lift
            var gg = powf(g, 0.94) * 0.98 + lift * 0.95
            var bb = powf(b, 0.96) * 0.88 + lift * 1.15
            let lum = 0.299 * rr + 0.587 * gg + 0.114 * bb
            rr = mix(lum, rr, 0.92)
            gg = mix(lum, gg, 0.88)
            bb = mix(lum, bb, 0.84)
            return (sCurve(rr, 0.16), sCurve(gg, 0.16), sCurve(bb, 0.12))
        },
        buildPreset(
            id: "builtin.pro400h",
            name: "Fuji Pro 400H",
            subtitle: "日系清透 · 青绿草木 · 通透灰阶",
            dim: 17
        ) { r, g, b in
            let lift: Float = 0.045
            var rr = r * 0.89 + lift * 0.8
            var gg = powf(g, 0.94) * 1.04 + lift * 1.25
            var bb = powf(b, 0.93) * 1.02 + lift * 1.2
            let lum = 0.299 * rr + 0.587 * gg + 0.114 * bb
            rr = mix(lum, rr, 0.82)
            gg = mix(lum, gg, 0.94)
            bb = mix(lum, bb, 0.92)
            return (sCurve(rr, 0.12), sCurve(gg, 0.12), sCurve(bb, 0.08))
        },
        buildPreset(
            id: "builtin.hk_wong",
            name: "港风胶片绿",
            subtitle: "90s 胶片叙事 · 黄绿暗部 · 怀旧肌理",
            dim: 17
        ) { r, g, b in
            let lum = 0.299 * r + 0.587 * g + 0.114 * b
            let sh = max(0.0, (0.60 - lum) / 0.60)
            let rr = sCurve(r * 0.92 + 0.02 - 0.05 * sh, 0.28)
            let gg = sCurve(g * 1.07 + 0.045 + 0.08 * sh, 0.30)
            let bb = sCurve(b * 0.78 + 0.02 * sh, 0.22)
            let nLum = 0.299 * rr + 0.587 * gg + 0.114 * bb
            return (mix(nLum, rr, 0.88), mix(nLum, gg, 0.96), mix(nLum, bb, 0.78))
        },
    ]

    /// 将从 `.NP3`/`.NCP` 转换出的 17³ RGB 浮点数组包装为 CoreImage 3D LUT 滤镜预设
    static func fromNp3Model(_ parsed: ParsedNp3Model, displayTitle: String? = nil) -> ColorPresetItem? {
        let dim = 17
        let expected = dim * dim * dim * 3
        guard parsed.lut17Rgb.count == expected else { return nil }
        var rgba: [Float] = []
        rgba.reserveCapacity(dim * dim * dim * 4)
        var i = 0
        while i < expected {
            rgba.append(parsed.lut17Rgb[i])
            rgba.append(parsed.lut17Rgb[i + 1])
            rgba.append(parsed.lut17Rgb[i + 2])
            rgba.append(1.0)
            i += 3
        }
        let data = rgba.withUnsafeBytes { Data($0) }
        let title = displayTitle ?? parsed.name
        return ColorPresetItem(
            id: "np3.\(title).\(abs(parsed.dataset.hashValue))",
            name: title,
            subtitle: "尼康云创 .NP3 配方 (v\(parsed.version))",
            cubeDimension: dim,
            cubeData: data,
            isBuiltin: false
        )
    }

    /// 解析外部 `.cube` 3D LUT 文件（自动支持常见 17/32/33/64/65 维度，若大于 64 自动重采样至 64 适配 CoreImage）
    static func parseCubeFile(at url: URL) throws -> ColorPresetItem {
        let rawBytes = try Data(contentsOf: url)
        if rawBytes.starts(with: Data([0x4E, 0x43, 0x50, 0x00])) {
            throw CubeParseError.isNp3File
        }
        var text = String(data: rawBytes, encoding: .utf8)
            ?? String(data: rawBytes, encoding: .isoLatin1)
            ?? ""
        if text.hasPrefix("\u{FEFF}") {
            text.removeFirst()
        }
        var title = url.deletingPathExtension().lastPathComponent
        var dim = 0
        var domainMin = SIMD3<Float>(0, 0, 0)
        var domainMax = SIMD3<Float>(1, 1, 1)
        var samples: [SIMD3<Float>] = []

        for rawLine in text.split(whereSeparator: \.isNewline) {
            let line = rawLine.trimmingCharacters(in: .whitespaces)
            if line.isEmpty || line.hasPrefix("#") {
                continue
            }
            if line.hasPrefix("TITLE") {
                let cleaned = line
                    .dropFirst(5)
                    .trimmingCharacters(in: .whitespaces)
                    .trimmingCharacters(in: CharacterSet(charactersIn: "\""))
                if !cleaned.isEmpty {
                    title = cleaned
                }
                continue
            }
            if line.hasPrefix("LUT_3D_SIZE") {
                let parts = line.split(whereSeparator: \.isWhitespace)
                if parts.count >= 2, let parsed = Int(parts[1]) {
                    dim = parsed
                }
                continue
            }
            if line.hasPrefix("DOMAIN_MIN") {
                let vals = line.split(whereSeparator: \.isWhitespace).dropFirst().compactMap { Float($0) }
                if vals.count == 3 {
                    domainMin = SIMD3(vals[0], vals[1], vals[2])
                }
                continue
            }
            if line.hasPrefix("DOMAIN_MAX") {
                let vals = line.split(whereSeparator: \.isWhitespace).dropFirst().compactMap { Float($0) }
                if vals.count == 3 {
                    domainMax = SIMD3(vals[0], vals[1], vals[2])
                }
                continue
            }
            if line.hasPrefix("LUT_1D_SIZE") {
                throw CubeParseError.invalidHeader
            }

            let nums = line.split(whereSeparator: \.isWhitespace).compactMap { Float($0) }
            if nums.count == 3 {
                let span = simd_max(domainMax - domainMin, SIMD3<Float>(repeating: 1e-5))
                let norm = (SIMD3<Float>(nums[0], nums[1], nums[2]) - domainMin) / span
                samples.append(simd_clamp(norm, SIMD3<Float>(repeating: 0), SIMD3<Float>(repeating: 1)))
            }
        }

        guard dim >= 2, dim <= 128 else {
            throw CubeParseError.invalidSize(dim)
        }
        let expected = dim * dim * dim
        guard samples.count == expected else {
            throw CubeParseError.sampleCountMismatch(expected: expected, actual: samples.count)
        }

        // Apple CoreImage CIColorCubeWithColorSpace 上限为 64；对于常见的 65^3 LUT 自动重采样至 64^3
        let finalDim: Int
        let finalSamples: [SIMD3<Float>]
        if dim > 64 {
            finalDim = 64
            finalSamples = downsampleCube(samples: samples, from: dim, to: 64)
        } else {
            finalDim = dim
            finalSamples = samples
        }

        var floats: [Float] = []
        floats.reserveCapacity(finalSamples.count * 4)
        for rgb in finalSamples {
            floats.append(rgb.x)
            floats.append(rgb.y)
            floats.append(rgb.z)
            floats.append(1.0)
        }
        let data = floats.withUnsafeBytes { Data($0) }

        return ColorPresetItem(
            id: "cube.\(url.lastPathComponent).\(abs(url.path.hashValue))",
            name: title,
            subtitle: "外部 .cube 3D LUT (\(dim)³)",
            cubeDimension: finalDim,
            cubeData: data,
            isBuiltin: false
        )
    }

    /// GPU 渲染：`NSImage` + 预设 + 强度 (`0.0...1.0`) -> 调色后 `NSImage`
    static func renderPreview(
        image: NSImage,
        preset: ColorPresetItem,
        intensity: Double
    ) -> NSImage {
        guard let cg = image.cgImage(forProposedRect: nil, context: nil, hints: nil),
              let outCg = renderPreviewCG(cgImage: cg, preset: preset, intensity: intensity)
        else {
            return image
        }
        return NSImage(cgImage: outCg, size: image.size)
    }

    /// 线程安全的 CoreImage GPU 渲染：`CGImage` -> `CGImage`（适合在后台线程快速生成预览）
    static func renderPreviewCG(
        cgImage: CGImage,
        preset: ColorPresetItem,
        intensity: Double
    ) -> CGImage? {
        guard preset.cubeDimension >= 2, !preset.cubeData.isEmpty, intensity > 0.01 else {
            return cgImage
        }
        let ciInput = CIImage(cgImage: cgImage)
        guard let graded = applyCubeCI(to: ciInput, preset: preset, intensity: intensity) else {
            return nil
        }
        return ciContext.createCGImage(graded, from: ciInput.extent)
    }

    /// 导出成品套色 JPEG（支持直接处理源文件字节：自动纠正 EXIF 旋转 + 3D LUT 套色 + 高画质编码）
    static func renderJpegBytes(
        sourceImageBytes: Data,
        preset: ColorPresetItem,
        intensity: Double,
        quality: Double = 0.94
    ) -> Data? {
        guard let imgSource = CGImageSourceCreateWithData(sourceImageBytes as CFData, nil) else {
            return nil
        }
        let opts: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: 12000,
        ]
        guard let cg = CGImageSourceCreateThumbnailAtIndex(imgSource, 0, opts as CFDictionary) else {
            return nil
        }
        let ciInput = CIImage(cgImage: cg)
        let outputCI = applyCubeCI(to: ciInput, preset: preset, intensity: intensity) ?? ciInput
        guard let outCG = ciContext.createCGImage(outputCI, from: ciInput.extent) else {
            return nil
        }

        let mutableData = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(
            mutableData,
            UTType.jpeg.identifier as CFString,
            1,
            nil
        ) else {
            return nil
        }
        let destOpts: [CFString: Any] = [kCGImageDestinationLossyCompressionQuality: quality]
        CGImageDestinationAddImage(dest, outCG, destOpts as CFDictionary)
        guard CGImageDestinationFinalize(dest) else {
            return nil
        }
        return mutableData as Data
    }

    private static func applyCubeCI(
        to input: CIImage,
        preset: ColorPresetItem,
        intensity: Double
    ) -> CIImage? {
        guard let filter = CIFilter(name: "CIColorCubeWithColorSpace") else {
            return nil
        }
        filter.setValue(preset.cubeDimension, forKey: "inputCubeDimension")
        filter.setValue(preset.cubeData, forKey: "inputCubeData")
        filter.setValue(srgbSpace, forKey: "inputColorSpace")
        filter.setValue(input, forKey: kCIInputImageKey)
        guard let graded = filter.outputImage else {
            return nil
        }

        let alpha = min(max(intensity, 0), 1)
        if alpha >= 0.995 {
            return graded
        }

        // 将套色图按强度 alpha 线性混合回原图（使用 CIDissolveTransition 避免非预乘 alpha 叠亮）
        guard let dissolve = CIFilter(name: "CIDissolveTransition") else {
            return graded
        }
        dissolve.setValue(input, forKey: kCIInputImageKey)
        dissolve.setValue(graded, forKey: kCIInputTargetImageKey)
        dissolve.setValue(NSNumber(value: alpha), forKey: kCIInputTimeKey)
        return dissolve.outputImage ?? graded
    }

    private static func buildPreset(
        id: String,
        name: String,
        subtitle: String,
        dim: Int,
        transform: (Float, Float, Float) -> (Float, Float, Float)
    ) -> ColorPresetItem {
        var floats: [Float] = []
        floats.reserveCapacity(dim * dim * dim * 4)
        let denom = Float(dim - 1)
        for bIdx in 0..<dim {
            let b = Float(bIdx) / denom
            for gIdx in 0..<dim {
                let g = Float(gIdx) / denom
                for rIdx in 0..<dim {
                    let r = Float(rIdx) / denom
                    let (or, og, ob) = transform(r, g, b)
                    floats.append(min(max(or, 0), 1))
                    floats.append(min(max(og, 0), 1))
                    floats.append(min(max(ob, 0), 1))
                    floats.append(1.0)
                }
            }
        }
        let data = floats.withUnsafeBytes { Data($0) }
        return ColorPresetItem(
            id: id,
            name: name,
            subtitle: subtitle,
            cubeDimension: dim,
            cubeData: data,
            isBuiltin: true
        )
    }

    private static func sCurve(_ x: Float, _ strength: Float) -> Float {
        let clamped = min(max(x, 0), 1)
        let curved = clamped * clamped * (3.0 - 2.0 * clamped)
        return mix(clamped, curved, strength)
    }

    private static func mix(_ a: Float, _ b: Float, _ t: Float) -> Float {
        a * (1.0 - t) + b * t
    }

    private static func downsampleCube(samples: [SIMD3<Float>], from oldDim: Int, to newDim: Int) -> [SIMD3<Float>] {
        var out: [SIMD3<Float>] = []
        out.reserveCapacity(newDim * newDim * newDim)
        let denom = Double(newDim - 1)
        let oldMax = Double(oldDim - 1)
        for nb in 0..<newDim {
            let fb = (Double(nb) / denom) * oldMax
            let ob = min(Int(fb.rounded()), oldDim - 1)
            for ng in 0..<newDim {
                let fg = (Double(ng) / denom) * oldMax
                let og = min(Int(fg.rounded()), oldDim - 1)
                for nr in 0..<newDim {
                    let fr = (Double(nr) / denom) * oldMax
                    let o_r = min(Int(fr.rounded()), oldDim - 1)
                    out.append(samples[(ob * oldDim + og) * oldDim + o_r])
                }
            }
        }
        return out
    }
}
