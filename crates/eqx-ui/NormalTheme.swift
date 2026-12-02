import AppKit
import SwiftUI

enum NormalColor {
    static let canvas = Color(hex: 0x000000)
    static let line = Color(hex: 0x1C1C20)
    static let faint = Color(hex: 0x3D3D42)
    static let dim = Color(hex: 0x8A8990)
    static let mid = Color(hex: 0xB9B8B3)
    static let text = Color(hex: 0xF2F1EC)
    static let sel = Color(hex: 0x18181B)
    static let grid = Color(hex: 0x141417)
    static let gridZero = Color(hex: 0x2A2A30)
    static let meterOff = Color(hex: 0x1E1E22)
    static let ledOff = Color(hex: 0x26262A)
    static let over = Color(hex: 0xFFB340)
    static let amber = Color(hex: 0xFFB02E)
    static let error = Color(hex: 0xFF4D45)
    static let corrStroke = Color(hex: 0x9A9AA1)

    static let paramBlue = Color(hex: 0x4A95FF)
    static let paramGreen = Color(hex: 0x3FD486)
    static let paramWhite = Color(hex: 0xF2F1EC)
    static let paramOrange = Color(hex: 0xFF6B3D)

    enum Role {
        case blue, green, white, orange
    }

    static func accent() -> Color { UiPrefs.shared.accentColor }

    static func param(_ role: Role) -> Color {
        if UiPrefs.shared.colourCoding == .accent {
            return accent()
        }
        switch role {
        case .blue: return paramBlue
        case .green: return paramGreen
        case .white: return paramWhite
        case .orange: return paramOrange
        }
    }
}

enum NormalFont {
    static var body: Font { .pixel(11) }
    static var value: Font { .pixel(14) }
    static var big: Font { .pixel(22) }

    static func nsFont(size: CGFloat) -> NSFont {
        PixelFont.register()
        return NSFont(name: PixelFont.postScriptName, size: size) ?? NSFont.monospacedSystemFont(ofSize: size, weight: .regular)
    }
}

enum NormalFormat {
    static func hz(_ f: Double) -> String {
        if f < 1000 { return "\(Int(f.rounded())) Hz" }
        let k = f / 1000.0
        if k < 10 {
            let s = String(format: "%.1f", k)
            return (s.hasSuffix(".0") ? String(s.dropLast(2)) : s) + " kHz"
        }
        return "\(Int(k.rounded())) kHz"
    }

    static func hzShort(_ f: Double) -> String {
        if f < 1000 { return "\(Int(f.rounded()))" }
        let k = f / 1000.0
        if k < 10 {
            let s = String(format: "%.1f", k)
            return (s.hasSuffix(".0") ? String(s.dropLast(2)) : s) + "k"
        }
        return "\(Int(k.rounded()))k"
    }

    static func db(_ v: Double, digits: Int = 1, unit: Bool = true) -> String {
        let clamped = abs(v) < 0.05 ? 0.0 : v
        let sign = clamped > 0 ? "+" : (clamped < 0 ? "−" : "")
        let mag = String(format: "%.\(digits)f", abs(clamped))
        return unit ? "\(sign)\(mag) dB" : "\(sign)\(mag)"
    }

    static func balance(_ v: Double, compact: Bool = false) -> String {
        let pct = Int((v * 100).rounded())
        if pct == 0 { return "Center" }
        if compact { return (pct < 0 ? "L" : "R") + "\(abs(pct))" }
        return (pct < 0 ? "Left " : "Right ") + "\(abs(pct))"
    }

    static func parseNumber(_ text: String) -> Double? {
        let clean = text.trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased()
            .replacingOccurrences(of: "−", with: "-")
        guard let regex = try? NSRegularExpression(pattern: "[-+]?\\d*\\.?\\d+"),
              let match = regex.firstMatch(in: clean, range: NSRange(clean.startIndex..., in: clean)),
              let range = Range(match.range, in: clean),
              var val = Double(clean[range]) else {
            return nil
        }
        let suffix = clean[range.upperBound...].trimmingCharacters(in: .whitespaces)
        if suffix.hasPrefix("k") { val *= 1000.0 }
        if suffix.hasPrefix("l") { val = -abs(val) }
        return val
    }
}

// MARK: - Navigation & Shared Normal Router State

enum NormalOverlay: Equatable {
    case save(PresetKind, thenLoad: String? = nil)
    case unsavedPreset(nextName: String, kind: PresetKind)
    case `import`
    case delete(String, PresetKind)
    case setup
    case about
}

enum NormalParametricViewMode: String {
    case chips, table
}

@MainActor
@Observable
final class NormalUiState {
    var manageKind: PresetKind? = nil
    var overlay: NormalOverlay? = nil
    var hpFindView = false
    var selectedFxIndex = 0
    var selectedGraphicIndex = 5
    var selectedAppKey: String? = nil
    var paramViewMode: NormalParametricViewMode = .chips
    var dbRange: Double = 12.0
    var graphicHintUntil: Date = .distantPast
    var toastText: String? = nil
    var toastUndoAction: (() -> Void)? = nil
    var toastHovering = false
    var openTypePickerTrigger = 0
    var importPreview: EqxStore.ApoImportPreview? = nil

    private var toastTask: Task<Void, Never>? = nil

    func showToast(_ message: String, undo: (() -> Void)? = nil) {
        toastText = message
        toastUndoAction = undo
        toastTask?.cancel()
        let timeout: Double = undo != nil ? 5.0 : 2.2
        toastTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(timeout))
            while !Task.isCancelled, let self, self.toastHovering {
                try? await Task.sleep(for: .seconds(1.0))
            }
            if !Task.isCancelled {
                self?.toastText = nil
                self?.toastUndoAction = nil
            }
        }
    }

    func dismissToast() {
        toastTask?.cancel()
        toastText = nil
        toastUndoAction = nil
    }

    func requestLoadPreset(_ name: String, kind: PresetKind, store: EqxStore, afterLoad: (() -> Void)? = nil) {
        if store.isPresetEdited(kind) {
            overlay = .unsavedPreset(nextName: name, kind: kind)
        } else {
            store.loadPreset(name, kind: kind)
            afterLoad?()
        }
    }

    func showLockedHint() {
        graphicHintUntil = Date().addingTimeInterval(3.5)
        let deadline = graphicHintUntil
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(3.6))
            if let self, self.graphicHintUntil <= deadline {
                self.graphicHintUntil = .distantPast
            }
        }
    }
}

// MARK: - Basic TE Primitives

struct NormalLed: View {
    var on: Bool
    var color: Color = NormalColor.accent()
    var offFill: Color = NormalColor.ledOff
    var offStroke: Color = NormalColor.faint

    var body: some View {
        Circle()
            .fill(on ? color : offFill)
            .overlay(Circle().strokeBorder(on ? color : offStroke, lineWidth: 1))
            .frame(width: 7, height: 7)
    }
}

struct NormalButton: View {
    var title: String = ""
    var isOn: Bool = false
    var hasLed: Bool = false
    var ledOn: Bool = false
    var ledColor: Color = NormalColor.accent()
    var borderColor: Color? = nil
    var textColor: Color? = nil
    var small: Bool = false
    var width: CGFloat? = nil
    var disabled: Bool = false
    var helpText: String = ""
    var action: () -> Void

    @State private var hovering = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 7) {
                if hasLed {
                    NormalLed(on: ledOn, color: ledColor)
                }
                if !title.isEmpty {
                    Text(title)
                        .font(NormalFont.body)
                        .lineLimit(1)
                }
            }
            .foregroundStyle(textColor ?? (disabled ? NormalColor.dim : NormalColor.text))
            .padding(.horizontal, small ? 8 : 10)
            .frame(width: width, height: small ? 22 : 26)
            .contentShape(Rectangle())
            .overlay(
                Rectangle().strokeBorder(
                    borderColor ?? (isOn ? NormalColor.text : (hovering && !disabled ? NormalColor.dim : NormalColor.faint)),
                    lineWidth: 1
                )
            )
        }
        .buttonStyle(.plain)
        .disabled(disabled)
        .opacity(disabled ? 0.45 : 1.0)
        .onHover { hovering = $0 }
        .help(helpText)
    }
}

struct NormalSectionHeader: View {
    var title: String
    init(_ title: String) { self.title = title }

    var body: some View {
        HStack(spacing: 10) {
            Text(title)
                .font(NormalFont.body)
                .foregroundStyle(NormalColor.dim)
                .fixedSize()
            Rectangle()
                .fill(NormalColor.line)
                .frame(height: 1)
        }
        .frame(height: 22)
    }
}

struct NormalKeycap: View {
    var symbol: String
    var size: CGFloat = 18

    var body: some View {
        Text(symbol)
            .font(NormalFont.body)
            .foregroundStyle(NormalColor.mid)
            .padding(.horizontal, 4)
            .frame(minWidth: size, minHeight: size)
            .overlay(Rectangle().strokeBorder(NormalColor.faint, lineWidth: 1))
    }
}

// MARK: - Pictograms

enum NormalIconKind {
    case sound, effects, phones, apps, settings, power, search, caret, grip, plus, play, laptop, jack, doc, phone, plug, lock, warn
    case fx(EffectKind)
    case filter(FilterType)
}

struct NormalPictogram: View {
    var kind: NormalIconKind
    var color: Color = .primary

    var body: some View {
        switch kind {
        case .sound:
            Canvas { ctx, _ in
                var p = Path()
                p.move(to: CGPoint(x: 3, y: 2)); p.addLine(to: CGPoint(x: 3, y: 14))
                p.move(to: CGPoint(x: 8, y: 2)); p.addLine(to: CGPoint(x: 8, y: 14))
                p.move(to: CGPoint(x: 13, y: 2)); p.addLine(to: CGPoint(x: 13, y: 14))
                ctx.stroke(p, with: .color(color), lineWidth: 1.5)
                var k = Path()
                k.move(to: CGPoint(x: 1, y: 10)); k.addLine(to: CGPoint(x: 5, y: 10))
                k.move(to: CGPoint(x: 6, y: 5)); k.addLine(to: CGPoint(x: 10, y: 5))
                k.move(to: CGPoint(x: 11, y: 8)); k.addLine(to: CGPoint(x: 15, y: 8))
                ctx.stroke(k, with: .color(color), lineWidth: 2)
            }.frame(width: 16, height: 16)
        case .effects:
            Canvas { ctx, _ in
                var p = Path()
                p.addRect(CGRect(x: 1, y: 5, width: 4, height: 6))
                p.addRect(CGRect(x: 11, y: 5, width: 4, height: 6))
                p.move(to: CGPoint(x: 5, y: 8)); p.addLine(to: CGPoint(x: 11, y: 8))
                ctx.stroke(p, with: .color(color), lineWidth: 1.5)
            }.frame(width: 16, height: 16)
        case .phones:
            Canvas { ctx, _ in
                var p = Path()
                p.move(to: CGPoint(x: 2, y: 11))
                p.addArc(center: CGPoint(x: 8, y: 8), radius: 6, startAngle: .degrees(180), endAngle: .degrees(0), clockwise: false)
                p.addLine(to: CGPoint(x: 14, y: 11))
                p.addRect(CGRect(x: 1.5, y: 10, width: 3, height: 5))
                p.addRect(CGRect(x: 11.5, y: 10, width: 3, height: 5))
                ctx.stroke(p, with: .color(color), lineWidth: 1.5)
            }.frame(width: 16, height: 16)
        case .apps:
            Canvas { ctx, _ in
                var p = Path()
                p.addRect(CGRect(x: 2, y: 2, width: 5, height: 5))
                p.addRect(CGRect(x: 9, y: 2, width: 5, height: 5))
                p.addRect(CGRect(x: 2, y: 9, width: 5, height: 5))
                p.addEllipse(in: CGRect(x: 9, y: 9, width: 5, height: 5))
                ctx.stroke(p, with: .color(color), lineWidth: 1.5)
            }.frame(width: 16, height: 16)
        case .settings:
            Canvas { ctx, _ in
                var p = Path()
                p.move(to: CGPoint(x: 1, y: 5)); p.addLine(to: CGPoint(x: 15, y: 5))
                p.move(to: CGPoint(x: 1, y: 11)); p.addLine(to: CGPoint(x: 15, y: 11))
                ctx.stroke(p, with: .color(color), lineWidth: 1.5)
                ctx.fill(Path(ellipseIn: CGRect(x: 3, y: 3, width: 4, height: 4)), with: .color(color))
                ctx.fill(Path(ellipseIn: CGRect(x: 9, y: 9, width: 4, height: 4)), with: .color(color))
            }.frame(width: 16, height: 16)
        case .power:
            Canvas { ctx, _ in
                var p = Path()
                p.move(to: CGPoint(x: 8, y: 1.5)); p.addLine(to: CGPoint(x: 8, y: 7.5))
                p.addArc(center: CGPoint(x: 8, y: 8.5), radius: 5.2, startAngle: .degrees(-50), endAngle: .degrees(230), clockwise: false)
                ctx.stroke(p, with: .color(color), lineWidth: 1.5)
            }.frame(width: 16, height: 16)
        case .search:
            Canvas { ctx, _ in
                var p = Path()
                p.addEllipse(in: CGRect(x: 2.5, y: 2.5, width: 9, height: 9))
                p.move(to: CGPoint(x: 10.5, y: 10.5)); p.addLine(to: CGPoint(x: 14.5, y: 14.5))
                ctx.stroke(p, with: .color(color), lineWidth: 1.5)
            }.frame(width: 16, height: 16)
        case .caret:
            Canvas { ctx, _ in
                var p = Path()
                p.move(to: CGPoint(x: 0, y: 0)); p.addLine(to: CGPoint(x: 8, y: 0)); p.addLine(to: CGPoint(x: 4, y: 5)); p.closeSubpath()
                ctx.fill(p, with: .color(color))
            }.frame(width: 8, height: 5)
        case .grip:
            Canvas { ctx, _ in
                for row in 0..<3 {
                    let y = CGFloat(1 + row * 5)
                    ctx.fill(Path(CGRect(x: 1, y: y, width: 2, height: 2)), with: .color(color))
                    ctx.fill(Path(CGRect(x: 7, y: y, width: 2, height: 2)), with: .color(color))
                }
            }.frame(width: 10, height: 14)
        case .plus:
            Canvas { ctx, _ in
                var p = Path()
                p.move(to: CGPoint(x: 5, y: 1)); p.addLine(to: CGPoint(x: 5, y: 9))
                p.move(to: CGPoint(x: 1, y: 5)); p.addLine(to: CGPoint(x: 9, y: 5))
                ctx.stroke(p, with: .color(color), lineWidth: 1.3)
            }.frame(width: 10, height: 10)
        case .play:
            Canvas { ctx, _ in
                var p = Path()
                p.move(to: CGPoint(x: 1, y: 0)); p.addLine(to: CGPoint(x: 8, y: 4)); p.addLine(to: CGPoint(x: 1, y: 8)); p.closeSubpath()
                ctx.fill(p, with: .color(color))
            }.frame(width: 8, height: 8)
        case .laptop:
            Canvas { ctx, _ in
                var p = Path()
                p.addRect(CGRect(x: 3, y: 3, width: 10, height: 7))
                p.move(to: CGPoint(x: 1, y: 13)); p.addLine(to: CGPoint(x: 15, y: 13))
                ctx.stroke(p, with: .color(color), lineWidth: 1.5)
            }.frame(width: 16, height: 16)
        case .jack:
            Canvas { ctx, _ in
                var p = Path()
                p.move(to: CGPoint(x: 8, y: 1)); p.addLine(to: CGPoint(x: 8, y: 5))
                p.addRect(CGRect(x: 6, y: 5, width: 4, height: 4))
                p.move(to: CGPoint(x: 7, y: 9)); p.addLine(to: CGPoint(x: 7, y: 15))
                p.move(to: CGPoint(x: 9, y: 9)); p.addLine(to: CGPoint(x: 9, y: 15))
                ctx.stroke(p, with: .color(color), lineWidth: 1.5)
            }.frame(width: 16, height: 16)
        case .doc:
            Canvas { ctx, _ in
                var p = Path()
                p.move(to: CGPoint(x: 3, y: 1)); p.addLine(to: CGPoint(x: 10, y: 1)); p.addLine(to: CGPoint(x: 13, y: 4)); p.addLine(to: CGPoint(x: 13, y: 15)); p.addLine(to: CGPoint(x: 3, y: 15)); p.closeSubpath()
                p.move(to: CGPoint(x: 10, y: 1)); p.addLine(to: CGPoint(x: 10, y: 4)); p.addLine(to: CGPoint(x: 13, y: 4))
                p.move(to: CGPoint(x: 5.5, y: 8)); p.addLine(to: CGPoint(x: 10.5, y: 8))
                p.move(to: CGPoint(x: 5.5, y: 11)); p.addLine(to: CGPoint(x: 10.5, y: 11))
                ctx.stroke(p, with: .color(color), lineWidth: 1.4)
            }.frame(width: 16, height: 16)
        case .phone:
            Canvas { ctx, _ in
                var p = Path()
                p.move(to: CGPoint(x: 3.5, y: 2)); p.addLine(to: CGPoint(x: 6.5, y: 2)); p.addLine(to: CGPoint(x: 7.5, y: 5.2)); p.addLine(to: CGPoint(x: 5.8, y: 6.5))
                p.addLine(to: CGPoint(x: 9.5, y: 10.2)); p.addLine(to: CGPoint(x: 10.8, y: 8.5)); p.addLine(to: CGPoint(x: 14, y: 9.5)); p.addLine(to: CGPoint(x: 14, y: 12.8))
                p.addCurve(to: CGPoint(x: 3.5, y: 2), control1: CGPoint(x: 9, y: 14.5), control2: CGPoint(x: 1.5, y: 7))
                ctx.stroke(p, with: .color(color), lineWidth: 1.4)
            }.frame(width: 16, height: 16)
        case .plug:
            Canvas { ctx, _ in
                var p = Path()
                p.move(to: CGPoint(x: 2, y: 20)); p.addLine(to: CGPoint(x: 16, y: 20))
                p.addRect(CGRect(x: 16, y: 12, width: 12, height: 16))
                p.move(to: CGPoint(x: 28, y: 16)); p.addLine(to: CGPoint(x: 34, y: 16))
                p.move(to: CGPoint(x: 28, y: 24)); p.addLine(to: CGPoint(x: 34, y: 24))
                p.move(to: CGPoint(x: 46, y: 16)); p.addLine(to: CGPoint(x: 42, y: 16))
                p.move(to: CGPoint(x: 46, y: 24)); p.addLine(to: CGPoint(x: 42, y: 24))
                p.addRect(CGRect(x: 46, y: 12, width: 10, height: 16))
                p.move(to: CGPoint(x: 56, y: 20)); p.addLine(to: CGPoint(x: 62, y: 20))
                ctx.stroke(p, with: .color(color), lineWidth: 1.5)
            }.frame(width: 64, height: 40)
        case .lock:
            Canvas { ctx, _ in
                var p = Path()
                p.addRect(CGRect(x: 20, y: 17, width: 24, height: 18))
                p.move(to: CGPoint(x: 25, y: 17))
                p.addArc(center: CGPoint(x: 32, y: 12), radius: 7, startAngle: .degrees(180), endAngle: .degrees(0), clockwise: false)
                p.addLine(to: CGPoint(x: 39, y: 17))
                p.move(to: CGPoint(x: 32, y: 24)); p.addLine(to: CGPoint(x: 32, y: 29))
                ctx.stroke(p, with: .color(color), lineWidth: 1.5)
            }.frame(width: 64, height: 40)
        case .warn:
            Canvas { ctx, _ in
                var p = Path()
                p.move(to: CGPoint(x: 32, y: 4)); p.addLine(to: CGPoint(x: 52, y: 36)); p.addLine(to: CGPoint(x: 12, y: 36)); p.closeSubpath()
                p.move(to: CGPoint(x: 32, y: 15)); p.addLine(to: CGPoint(x: 32, y: 25))
                p.move(to: CGPoint(x: 32, y: 29)); p.addLine(to: CGPoint(x: 32, y: 31))
                ctx.stroke(p, with: .color(color), lineWidth: 1.5)
            }.frame(width: 64, height: 40)
        case .fx(let k):
            Canvas { ctx, _ in
                var p = Path()
                switch k {
                case .compressor:
                    p.move(to: CGPoint(x: 2, y: 16)); p.addLine(to: CGPoint(x: 8, y: 4)); p.addLine(to: CGPoint(x: 14, y: 16)); p.addLine(to: CGPoint(x: 20, y: 10)); p.addLine(to: CGPoint(x: 26, y: 16))
                    var d = Path()
                    d.move(to: CGPoint(x: 1, y: 7)); d.addLine(to: CGPoint(x: 27, y: 7))
                    ctx.stroke(d, with: .color(color), style: StrokeStyle(lineWidth: 1.2, dash: [2, 2]))
                case .crossfeed:
                    p.move(to: CGPoint(x: 2, y: 4)); p.addLine(to: CGPoint(x: 8, y: 4)); p.addLine(to: CGPoint(x: 20, y: 16)); p.addLine(to: CGPoint(x: 26, y: 16))
                    p.move(to: CGPoint(x: 2, y: 16)); p.addLine(to: CGPoint(x: 8, y: 16)); p.addLine(to: CGPoint(x: 20, y: 4)); p.addLine(to: CGPoint(x: 26, y: 4))
                case .bass:
                    p.move(to: CGPoint(x: 1, y: 10))
                    p.addCurve(to: CGPoint(x: 10, y: 10), control1: CGPoint(x: 4, y: 2), control2: CGPoint(x: 7, y: 2))
                    p.addCurve(to: CGPoint(x: 19, y: 10), control1: CGPoint(x: 13, y: 18), control2: CGPoint(x: 16, y: 18))
                    p.addCurve(to: CGPoint(x: 27, y: 4), control1: CGPoint(x: 21, y: 4), control2: CGPoint(x: 24, y: 4))
                case .loudness:
                    p.move(to: CGPoint(x: 2, y: 16)); p.addLine(to: CGPoint(x: 26, y: 16))
                    for (x, top) in [(5.0, 9.0), (10.0, 4.0), (15.0, 8.0), (20.0, 2.0), (25.0, 6.0)] {
                        p.move(to: CGPoint(x: x, y: 16)); p.addLine(to: CGPoint(x: x, y: top))
                    }
                case .widener:
                    p.move(to: CGPoint(x: 14, y: 3)); p.addLine(to: CGPoint(x: 14, y: 17))
                    p.move(to: CGPoint(x: 3, y: 10)); p.addLine(to: CGPoint(x: 25, y: 10))
                    p.move(to: CGPoint(x: 7, y: 6)); p.addLine(to: CGPoint(x: 3, y: 10)); p.addLine(to: CGPoint(x: 7, y: 14))
                    p.move(to: CGPoint(x: 21, y: 6)); p.addLine(to: CGPoint(x: 25, y: 10)); p.addLine(to: CGPoint(x: 21, y: 14))
                case .exciter:
                    p.addEllipse(in: CGRect(x: 10, y: 6, width: 8, height: 8))
                    p.move(to: CGPoint(x: 14, y: 1)); p.addLine(to: CGPoint(x: 14, y: 4))
                    p.move(to: CGPoint(x: 14, y: 16)); p.addLine(to: CGPoint(x: 14, y: 19))
                    p.move(to: CGPoint(x: 5, y: 10)); p.addLine(to: CGPoint(x: 8, y: 10))
                    p.move(to: CGPoint(x: 20, y: 10)); p.addLine(to: CGPoint(x: 23, y: 10))
                case .tube:
                    p.move(to: CGPoint(x: 3, y: 15))
                    p.addCurve(to: CGPoint(x: 25, y: 15), control1: CGPoint(x: 9, y: 2), control2: CGPoint(x: 19, y: 2))
                    p.move(to: CGPoint(x: 3, y: 18)); p.addLine(to: CGPoint(x: 25, y: 18))
                case .magicBoost:
                    p.addRect(CGRect(x: 6, y: 2, width: 16, height: 16))
                    p.addEllipse(in: CGRect(x: 10, y: 8, width: 8, height: 8))
                    p.addEllipse(in: CGRect(x: 12.8, y: 4.3, width: 2.4, height: 2.4))
                case .deEsser:
                    p.move(to: CGPoint(x: 2, y: 10)); p.addLine(to: CGPoint(x: 8, y: 10))
                    p.addLine(to: CGPoint(x: 11, y: 3)); p.addLine(to: CGPoint(x: 15, y: 17))
                    p.addLine(to: CGPoint(x: 18, y: 10)); p.addLine(to: CGPoint(x: 26, y: 10))
                    p.move(to: CGPoint(x: 11, y: 10)); p.addLine(to: CGPoint(x: 17, y: 10))
                case .reverb:
                    for x in [4.0, 10.0, 16.0, 22.0] {
                        let top = x == 4.0 ? 3.0 : (x == 10.0 ? 6.0 : (x == 16.0 ? 9.0 : 12.0))
                        p.move(to: CGPoint(x: x, y: 17)); p.addLine(to: CGPoint(x: x, y: top))
                    }
                case .autoGain:
                    p.addEllipse(in: CGRect(x: 5, y: 2, width: 18, height: 16))
                    p.move(to: CGPoint(x: 14, y: 10)); p.addLine(to: CGPoint(x: 20, y: 5))
                case .stereoUtil:
                    p.move(to: CGPoint(x: 3, y: 6)); p.addLine(to: CGPoint(x: 25, y: 6))
                    p.move(to: CGPoint(x: 21, y: 3)); p.addLine(to: CGPoint(x: 25, y: 6)); p.addLine(to: CGPoint(x: 21, y: 9))
                    p.move(to: CGPoint(x: 25, y: 14)); p.addLine(to: CGPoint(x: 3, y: 14))
                    p.move(to: CGPoint(x: 7, y: 11)); p.addLine(to: CGPoint(x: 3, y: 14)); p.addLine(to: CGPoint(x: 7, y: 17))
                case .convolver:
                    p.move(to: CGPoint(x: 3, y: 16)); p.addLine(to: CGPoint(x: 6, y: 3))
                    p.addCurve(to: CGPoint(x: 25, y: 16), control1: CGPoint(x: 9, y: 14), control2: CGPoint(x: 16, y: 16))
                case .audioUnit:
                    p.addRect(CGRect(x: 4, y: 4, width: 20, height: 12))
                    p.move(to: CGPoint(x: 9, y: 4)); p.addLine(to: CGPoint(x: 9, y: 16))
                    p.move(to: CGPoint(x: 19, y: 4)); p.addLine(to: CGPoint(x: 19, y: 16))
                }
                ctx.stroke(p, with: .color(color), lineWidth: 1.5)
            }.frame(width: 28, height: 20)
        case .filter(let t):
            Canvas { ctx, _ in
                var p = Path()
                switch t {
                case .Peak:
                    p.move(to: CGPoint(x: 1, y: 10))
                    p.addCurve(to: CGPoint(x: 9, y: 2), control1: CGPoint(x: 5, y: 10), control2: CGPoint(x: 6, y: 2))
                    p.addCurve(to: CGPoint(x: 17, y: 10), control1: CGPoint(x: 13, y: 2), control2: CGPoint(x: 13, y: 10))
                case .LowShelf:
                    p.move(to: CGPoint(x: 1, y: 3)); p.addLine(to: CGPoint(x: 5, y: 3))
                    p.addCurve(to: CGPoint(x: 12, y: 10), control1: CGPoint(x: 8, y: 3), control2: CGPoint(x: 9, y: 10))
                    p.addLine(to: CGPoint(x: 17, y: 10))
                case .HighShelf:
                    p.move(to: CGPoint(x: 1, y: 10)); p.addLine(to: CGPoint(x: 6, y: 10))
                    p.addCurve(to: CGPoint(x: 13, y: 3), control1: CGPoint(x: 9, y: 10), control2: CGPoint(x: 10, y: 3))
                    p.addLine(to: CGPoint(x: 17, y: 3))
                case .HighPass:
                    p.move(to: CGPoint(x: 1, y: 11))
                    p.addCurve(to: CGPoint(x: 8, y: 3), control1: CGPoint(x: 3, y: 5), control2: CGPoint(x: 5, y: 3))
                    p.addLine(to: CGPoint(x: 17, y: 3))
                case .LowPass:
                    p.move(to: CGPoint(x: 1, y: 3)); p.addLine(to: CGPoint(x: 10, y: 3))
                    p.addCurve(to: CGPoint(x: 17, y: 11), control1: CGPoint(x: 13, y: 3), control2: CGPoint(x: 15, y: 5))
                case .Notch:
                    p.move(to: CGPoint(x: 1, y: 3)); p.addLine(to: CGPoint(x: 7, y: 3)); p.addLine(to: CGPoint(x: 9, y: 11)); p.addLine(to: CGPoint(x: 11, y: 3)); p.addLine(to: CGPoint(x: 17, y: 3))
                case .BandPass:
                    p.move(to: CGPoint(x: 1, y: 11)); p.addLine(to: CGPoint(x: 6, y: 11)); p.addLine(to: CGPoint(x: 9, y: 3)); p.addLine(to: CGPoint(x: 12, y: 11)); p.addLine(to: CGPoint(x: 17, y: 11))
                case .AllPass:
                    p.move(to: CGPoint(x: 1, y: 7)); p.addLine(to: CGPoint(x: 17, y: 7))
                case .TiltShelf:
                    p.move(to: CGPoint(x: 1, y: 10)); p.addLine(to: CGPoint(x: 17, y: 3))
                }
                ctx.stroke(p, with: .color(color), lineWidth: 1.3)
            }.frame(width: 18, height: 13)
        }
    }
}

// MARK: - Marquee Text

struct NormalMarquee: View {
    var text: String
    var font: Font = NormalFont.body
    var color: Color = NormalColor.text

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var containerWidth: CGFloat = 0
    @State private var textWidth: CGFloat = 0
    @State private var hovering = false
    @State private var offsetX: CGFloat = 0
    @State private var running = false

    private var overflows: Bool { textWidth > containerWidth + 1 && containerWidth > 4 }

    var body: some View {
        Text(text)
            .font(font)
            .lineLimit(1)
            .opacity(0)
            .frame(minWidth: 0, maxWidth: .infinity, alignment: .leading)
            .background(GeometryReader { g in
                Color.clear.onAppear { containerWidth = g.size.width }
                    .onChange(of: g.size.width) { _, w in containerWidth = w }
            })
            .overlay(alignment: .leading) {
                Text(text)
                    .font(font)
                    .foregroundStyle(color)
                    .lineLimit(1)
                    .fixedSize()
                    .background(GeometryReader { g in
                        Color.clear.onAppear { textWidth = g.size.width }
                            .onChange(of: g.size.width) { _, w in textWidth = w }
                    })
                    .offset(x: offsetX)
            }
            .clipped()
            .mask {
                if overflows {
                    LinearGradient(
                        stops: [
                            .init(color: .clear, location: running ? 0 : 0),
                            .init(color: .black, location: running ? 0.08 : 0),
                            .init(color: .black, location: 0.85),
                            .init(color: .clear, location: 1.0)
                        ],
                        startPoint: .leading,
                        endPoint: .trailing
                    )
                } else {
                    Color.black
                }
            }
            .onHover { inside in
                hovering = inside
                if inside && overflows && !reduceMotion && !running {
                    startScrollOnce()
                }
            }
            .help(text)
    }

    private func startScrollOnce() {
        let dist = max(0, textWidth - containerWidth + 24)
        guard dist > 0 else { return }
        running = true
        let dur = Double(dist / 40.0)
        withAnimation(.linear(duration: dur)) {
            offsetX = -dist
        }
        Task {
            try? await Task.sleep(for: .seconds(dur + 0.9))
            withAnimation(.easeInOut(duration: 0.4)) {
                offsetX = 0
            }
            try? await Task.sleep(for: .seconds(0.45))
            running = false
        }
    }
}

// MARK: - Interactive Value Control (Drag / Scroll / Option-click or menu to reset)

struct NormalValueControl: View {
    var displayText: String
    var editInitialText: String = ""
    var font: Font = NormalFont.value
    var color: Color
    var disabled: Bool = false
    var onBeginUndo: () -> Void
    var onDeltaSteps: (Double) -> Void
    var onCommitNumber: (Double) -> Void = { _ in }
    var onReset: () -> Void

    @State private var dragging = false
    @State private var hovering = false
    @State private var accumDy: CGFloat = 0

    var body: some View {
        Text(displayText)
            .font(font)
            .foregroundStyle(disabled ? NormalColor.dim : color)
            .lineLimit(1)
            .fixedSize()
            .padding(.horizontal, 4)
            .padding(.vertical, 2)
            .background(hovering && !disabled ? NormalColor.sel : Color.clear)
            .overlay(Rectangle().strokeBorder(hovering && !disabled ? NormalColor.faint : Color.clear, lineWidth: 1))
            .contentShape(Rectangle())
            .onHover { hovering = $0 }
            .modifier(ScrollWheelModifier { dy in
                guard !disabled else { return }
                onBeginUndo()
                onDeltaSteps(dy > 0 ? 1 : -1)
            })
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { value in
                        guard !disabled else { return }
                        if !dragging && abs(value.translation.height) > 2 {
                            dragging = true
                            onBeginUndo()
                        }
                        if dragging {
                            let delta = -value.translation.height - accumDy
                            let steps = Int(delta / 4.0)
                            if steps != 0 {
                                accumDy += CGFloat(steps) * 4.0
                                onDeltaSteps(Double(steps))
                            }
                        }
                    }
                    .onEnded { value in
                        guard !disabled else { return }
                        let wasDrag = dragging || abs(value.translation.height) > 3
                        dragging = false
                        accumDy = 0
                        if !wasDrag, NSEvent.modifierFlags.contains(.option) {
                            onBeginUndo()
                            onReset()
                        }
                    }
            )
            .contextMenu {
                Button("Reset to Default") {
                    onBeginUndo()
                    onReset()
                }
            }
            .help("Drag or scroll to change. ⌥-click to reset.")
    }
}

// MARK: - Master Track Slider

struct NormalTrackSlider: View {
    var fraction: Double
    var centered: Bool = false
    var disabled: Bool = false
    var width: CGFloat = 84
    var onBeginUndo: () -> Void
    var onChangeFraction: (Double) -> Void
    var onReset: () -> Void

    @State private var didBegin = false

    var body: some View {
        let t = min(max(fraction, 0), 1)
        GeometryReader { geo in
            let w = geo.size.width
            let leftFrac = centered ? min(0.5, t) : 0.0
            let barW = centered ? abs(t - 0.5) * w : t * w
            ZStack(alignment: .leading) {
                Rectangle().fill(NormalColor.faint).frame(height: 2)
                Rectangle()
                    .fill(disabled ? NormalColor.dim : NormalColor.mid)
                    .frame(width: barW, height: 2)
                    .offset(x: leftFrac * w)
                Rectangle()
                    .fill(disabled ? NormalColor.dim : NormalColor.text)
                    .frame(width: 4, height: 12)
                    .offset(x: t * max(0, w - 4))
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
            .contentShape(Rectangle())
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { value in
                        guard !disabled else { return }
                        if !didBegin { didBegin = true; onBeginUndo() }
                        onChangeFraction(min(max(value.location.x / max(w, 1), 0), 1))
                    }
                    .onEnded { _ in
                        didBegin = false
                    }
            )
            .simultaneousGesture(
                TapGesture(count: 2).onEnded {
                    guard !disabled else { return }
                    didBegin = false
                    onBeginUndo()
                    onReset()
                }
            )
        }
        .frame(width: width, height: 14)
        .help("Drag or scroll to change\nDouble-click to reset")
    }
}

// MARK: - Segmented LED Slider

struct NormalSegmentedSlider: View {
    var segments: Int
    var fraction: Double
    var color: Color
    var height: CGFloat = 12
    var tickAtIndex: Int? = nil
    var amberFromIndex: Int? = nil
    var muted: Bool = false
    var disabled: Bool = false
    var onBeginUndo: () -> Void
    var onChangeFraction: (Double) -> Void
    var onReset: () -> Void

    @State private var didBegin = false

    var body: some View {
        let t = min(max(fraction, 0), 1)
        let lit = Int((t * Double(segments)).rounded())
        let totalHeight = tickAtIndex != nil ? height + 12 : height + 8
        GeometryReader { geo in
            let w = geo.size.width
            Canvas { ctx, size in
                guard segments > 0, size.width > 0 else { return }
                let gap: CGFloat = 2
                let tickW: CGFloat = 2
                let hasTick = tickAtIndex.map { $0 >= 0 && $0 < segments } ?? false
                let itemCount = segments + (hasTick ? 1 : 0)
                let totalGapW = CGFloat(max(0, itemCount - 1)) * gap
                let segW = max(1, (size.width - totalGapW - (hasTick ? tickW : 0)) / CGFloat(segments))
                let segY = (size.height - height) * 0.5
                let tickH = height + 10
                let tickY = (size.height - tickH) * 0.5
                let offColor = NormalColor.meterOff
                let mutedColor = NormalColor.faint
                let overColor = NormalColor.over
                let tickColor = Color(hex: 0x7E7E85)

                var x: CGFloat = 0
                for i in 0..<segments {
                    let isLit = i < lit
                    let segColor: Color
                    if !isLit {
                        segColor = offColor
                    } else if muted || disabled {
                        segColor = mutedColor
                    } else if let amberFromIndex, i >= amberFromIndex {
                        segColor = overColor
                    } else {
                        segColor = color
                    }
                    ctx.fill(Path(CGRect(x: x, y: segY, width: segW, height: height)), with: .color(segColor))
                    x += segW + gap
                    if tickAtIndex == i {
                        ctx.fill(Path(CGRect(x: x, y: tickY, width: tickW, height: tickH)), with: .color(tickColor))
                        x += tickW + gap
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .contentShape(Rectangle())
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { value in
                        guard !disabled else { return }
                        if !didBegin { didBegin = true; onBeginUndo() }
                        onChangeFraction(min(max(value.location.x / max(w, 1), 0), 1))
                    }
                    .onEnded { _ in didBegin = false }
            )
            .simultaneousGesture(
                TapGesture(count: 2).onEnded {
                    guard !disabled else { return }
                    didBegin = false
                    onBeginUndo()
                    onReset()
                }
            )
        }
        .frame(height: totalHeight)
        .help("Drag or scroll to change\nDouble-click to reset")
    }
}

// MARK: - Native Menu Button

struct NormalMenuButton<Label: View, MenuContent: View>: View {
    var width: CGFloat? = nil
    var small: Bool = false
    var disabled: Bool = false
    var helpText: String = ""
    @ViewBuilder var content: () -> MenuContent
    @ViewBuilder var label: () -> Label

    @State private var hovering = false

    var body: some View {
        HStack(spacing: 6) {
            label()
            NormalPictogram(kind: .caret, color: hovering && !disabled ? NormalColor.mid : NormalColor.dim)
        }
        .foregroundStyle(disabled ? NormalColor.dim : NormalColor.text)
        .padding(.horizontal, small ? 8 : 10)
        .frame(width: width, height: small ? 22 : 26)
        .background(hovering && !disabled ? NormalColor.sel : Color.clear)
        .overlay(Rectangle().strokeBorder(hovering && !disabled ? NormalColor.dim : NormalColor.faint, lineWidth: 1))
        .contentShape(Rectangle())
        .overlay {
            GeometryReader { geo in
                let sz = CGSize(width: max(1, geo.size.width), height: max(1, geo.size.height))
                Menu {
                    content()
                } label: {
                    Image(size: sz) { _ in }
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .frame(width: sz.width, height: sz.height)
            }
        }
        .fixedSize(horizontal: width == nil, vertical: true)
        .disabled(disabled)
        .opacity(disabled ? 0.45 : 1)
        .onHover { hovering = $0 }
        .help(helpText)
    }
}

struct NormalMenuOption: View {
    var title: String
    var note: String? = nil
    var isSelected: Bool = false
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack {
                if let note, !note.isEmpty {
                    Text(title) + Text("   \(note)").foregroundColor(.secondary)
                } else {
                    Text(title)
                }
                if isSelected {
                    Image(systemName: "checkmark")
                }
            }
        }
    }
}
