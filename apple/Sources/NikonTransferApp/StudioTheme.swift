import SwiftUI

/// 专业暗房工作室视觉设计体系（参考 Capture One / Leica FOTOS / macOS Pro App）
enum StudioTheme {
    // MARK: - 沉静石墨黑阶（Obsidian & Warm Graphite）
    static let bgCanvas = Color(red: 0.043, green: 0.047, blue: 0.059)       // #0B0C0F 主画布
    static let bgPanel = Color(red: 0.071, green: 0.078, blue: 0.098)        // #121419 侧栏/工具栏
    static let bgCard = Color(red: 0.098, green: 0.110, blue: 0.137)         // #191C23 卡片底面
    static let bgCardElevated = Color(red: 0.133, green: 0.149, blue: 0.184) // #22262F 悬停/抬升态
    static let bgMatteBlack = Color(red: 0.024, green: 0.027, blue: 0.035)   // #060709 检视纯黑底

    // MARK: - 精密光学边框与顶边高光
    static let borderSubtle = Color.white.opacity(0.075)
    static let borderHighlight = Color.white.opacity(0.13)
    static let borderStrong = Color.white.opacity(0.20)

    // MARK: - 尼康光学金与功能色
    static let nikonGold = Color(red: 0.969, green: 0.776, blue: 0.047)      // #F7C60C
    static let nikonGoldWarm = Color(red: 0.922, green: 0.659, blue: 0.020)  // #EBA805
    static let goldGradient = LinearGradient(
        colors: [
            Color(red: 1.000, green: 0.835, blue: 0.180),
            Color(red: 0.941, green: 0.710, blue: 0.020),
        ],
        startPoint: .topLeading,
        endPoint: .bottomTrailing
    )

    static let textPrimary = Color(red: 0.957, green: 0.965, blue: 0.976)    // #F4F6F9
    static let textSecondary = Color(red: 0.624, green: 0.655, blue: 0.714)  // #9FA7B6
    static let textMuted = Color(red: 0.431, green: 0.463, blue: 0.525)      // #6E7686

    static let accentEmerald = Color(red: 0.094, green: 0.761, blue: 0.545)  // #18C28B
    static let accentAmber = Color(red: 0.969, green: 0.635, blue: 0.098)    // #F7A219
    static let accentSky = Color(red: 0.251, green: 0.753, blue: 0.980)      // #40C0FA
    static let accentViolet = Color(red: 0.678, green: 0.569, blue: 0.988)   // #AD91FC
    static let accentDanger = Color(red: 0.945, green: 0.306, blue: 0.314)   // #F14E50
}

extension CameraMediaKind {
    var badgeColor: Color {
        switch self {
        case .rawNef: StudioTheme.accentAmber
        case .jpeg: StudioTheme.accentEmerald
        case .video: StudioTheme.accentSky
        case .heif: StudioTheme.accentViolet
        case .other: StudioTheme.textSecondary
        }
    }
}

extension ColorPresetItem {
    /// 每个预设的双色暗部/高光色标，用于在滤镜栏直观展示色彩倾向
    var swatchColors: (Color, Color) {
        switch id {
        case "builtin.original":
            return (Color(white: 0.38), Color(white: 0.82))
        case "builtin.airy":
            return (Color(red: 0.55, green: 0.78, blue: 0.88), Color(red: 0.95, green: 0.96, blue: 0.98))
        case "builtin.kodak_warm":
            return (Color(red: 0.56, green: 0.35, blue: 0.18), Color(red: 0.98, green: 0.79, blue: 0.42))
        case "builtin.classic_chrome":
            return (Color(red: 0.20, green: 0.36, blue: 0.42), Color(red: 0.80, green: 0.74, blue: 0.66))
        case "builtin.teal_orange":
            return (Color(red: 0.09, green: 0.54, blue: 0.62), Color(red: 0.96, green: 0.56, blue: 0.22))
        case "builtin.rich_mono":
            return (Color(white: 0.10), Color(white: 0.92))
        case "builtin.cinestill_800t":
            return (Color(red: 0.12, green: 0.48, blue: 0.58), Color(red: 0.96, green: 0.36, blue: 0.42))
        case "builtin.portra_400":
            return (Color(red: 0.64, green: 0.50, blue: 0.44), Color(red: 0.98, green: 0.86, blue: 0.76))
        case "builtin.pro400h":
            return (Color(red: 0.36, green: 0.64, blue: 0.58), Color(red: 0.88, green: 0.94, blue: 0.91))
        case "builtin.hk_wong":
            return (Color(red: 0.18, green: 0.44, blue: 0.28), Color(red: 0.88, green: 0.78, blue: 0.42))
        default:
            // 外部导入的 .cube 3D LUT 使用暖金-紫蓝专属色标
            return (StudioTheme.accentViolet, StudioTheme.nikonGold)
        }
    }
}
