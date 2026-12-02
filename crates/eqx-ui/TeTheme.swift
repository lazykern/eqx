import AppKit
import SwiftUI

enum TeColor {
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

enum TeFont {
    static var body: Font { .pixel(11) }
    static var value: Font { .pixel(14) }
    static var big: Font { .pixel(22) }

    static func nsFont(size: CGFloat) -> NSFont {
        PixelFont.register()
        return NSFont(name: PixelFont.postScriptName, size: size) ?? NSFont.monospacedSystemFont(ofSize: size, weight: .regular)
    }
}

enum TeFormat {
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
        if pct == 0 { return "Centre" }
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

// MARK: - Navigation & Shared TE Router State

enum TeOverlay: Equatable {
    case save(PresetKind, thenLoad: String? = nil)
    case unsavedPreset(nextName: String, kind: PresetKind)
    case `import`
    case delete(String, PresetKind)
    case setup
    case about
}

enum TeParametricViewMode: String {
    case chips, table
}

@MainActor
@Observable
final class TeUiState {
    var manageKind: PresetKind? = nil
    var overlay: TeOverlay? = nil
    var hpFindView = false
    var selectedFxIndex = 0
    var selectedGraphicIndex = 5
    var selectedAppKey: String? = nil
    var paramViewMode: TeParametricViewMode = .chips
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

struct TeLed: View {
    var on: Bool
    var color: Color = TeColor.accent()
    var offFill: Color = TeColor.ledOff
    var offStroke: Color = TeColor.faint

    var body: some View {
        Circle()
            .fill(on ? color : offFill)
            .overlay(Circle().strokeBorder(on ? color : offStroke, lineWidth: 1))
            .frame(width: 7, height: 7)
    }
}

struct TeButton: View {
    var title: String = ""
    var isOn: Bool = false
    var hasLed: Bool = false
    var ledOn: Bool = false
    var ledColor: Color = TeColor.accent()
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
                    TeLed(on: ledOn, color: ledColor)
                }
                if !title.isEmpty {
                    Text(title)
                        .font(TeFont.body)
                        .lineLimit(1)
                }
            }
            .foregroundStyle(textColor ?? (disabled ? TeColor.dim : TeColor.text))
            .padding(.horizontal, small ? 8 : 10)
            .frame(width: width, height: small ? 22 : 26)
            .contentShape(Rectangle())
            .overlay(
                Rectangle().strokeBorder(
                    borderColor ?? (isOn ? TeColor.text : (hovering && !disabled ? TeColor.dim : TeColor.faint)),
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

struct TeSectionHeader: View {
    var title: String
    init(_ title: String) { self.title = title }

    var body: some View {
        HStack(spacing: 10) {
            Text(title)
                .font(TeFont.body)
                .foregroundStyle(TeColor.dim)
                .fixedSize()
            Rectangle()
                .fill(TeColor.line)
                .frame(height: 1)
        }
        .frame(height: 22)
    }
}

struct TeKeycap: View {
    var symbol: String
    var size: CGFloat = 18

    var body: some View {
        Text(symbol)
            .font(TeFont.body)
            .foregroundStyle(TeColor.mid)
            .padding(.horizontal, 4)
            .frame(minWidth: size, minHeight: size)
            .overlay(Rectangle().strokeBorder(TeColor.faint, lineWidth: 1))
    }
}

// MARK: - Pictograms

enum TeIconKind {
    case sound, effects, phones, apps, settings, power, search, caret, grip, plus, play, laptop, jack, doc, phone, plug, lock, warn
    case fx(EffectKind)
    case filter(FilterType)
}

struct TePictogram: View {
    var kind: TeIconKind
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

struct TeMarquee: View {
    var text: String
    var font: Font = TeFont.body
    var color: Color = TeColor.text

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

// MARK: - Interactive Value Control (Drag / Scroll / Click to type / Option-click or menu to reset)

private struct TeSelectAllTextField: NSViewRepresentable {
    @Binding var text: String
    var font: NSFont
    var onCommit: () -> Void
    var onCancel: () -> Void

    func makeCoordinator() -> Coordinator {
        Coordinator(self)
    }

    func makeNSView(context: Context) -> NSTextField {
        let tf = NSTextField()
        tf.isBordered = false
        tf.drawsBackground = false
        tf.focusRingType = .none
        tf.font = font
        tf.textColor = NSColor(TeColor.text)
        tf.alignment = .left
        tf.lineBreakMode = .byTruncatingHead
        tf.delegate = context.coordinator
        tf.stringValue = text
        DispatchQueue.main.async {
            if let win = tf.window, win.firstResponder !== tf.currentEditor() {
                win.makeFirstResponder(tf)
                tf.selectText(nil)
            }
        }
        return tf
    }

    func updateNSView(_ nsView: NSTextField, context: Context) {
        context.coordinator.parent = self
        if nsView.currentEditor() == nil && nsView.stringValue != text {
            nsView.stringValue = text
        }
    }

    final class Coordinator: NSObject, NSTextFieldDelegate {
        var parent: TeSelectAllTextField
        private var finished = false

        init(_ parent: TeSelectAllTextField) {
            self.parent = parent
        }

        func controlTextDidChange(_ obj: Notification) {
            guard let tf = obj.object as? NSTextField else { return }
            parent.text = tf.stringValue
        }

        func control(_ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
            if commandSelector == #selector(NSResponder.insertNewline(_:)) {
                guard !finished else { return true }
                finished = true
                parent.text = (control as? NSTextField)?.stringValue ?? parent.text
                parent.onCommit()
                return true
            }
            if commandSelector == #selector(NSResponder.cancelOperation(_:)) {
                guard !finished else { return true }
                finished = true
                parent.onCancel()
                return true
            }
            return false
        }

        func controlTextDidEndEditing(_ obj: Notification) {
            guard !finished else { return }
            finished = true
            if let tf = obj.object as? NSTextField {
                parent.text = tf.stringValue
            }
            parent.onCommit()
        }
    }
}

struct TeValueControl: View {
    var displayText: String
    var editInitialText: String
    var font: Font = TeFont.value
    var color: Color
    var disabled: Bool = false
    var onBeginUndo: () -> Void
    var onDeltaSteps: (Double) -> Void
    var onCommitNumber: (Double) -> Void
    var onReset: () -> Void

    @State private var editing = false
    @State private var draft = ""
    @State private var dragging = false
    @State private var hovering = false
    @State private var accumDy: CGFloat = 0

    var body: some View {
        ZStack(alignment: .leading) {
            if editing {
                TeSelectAllTextField(
                    text: $draft,
                    font: TeFont.nsFont(size: 11),
                    onCommit: { commitEdit() },
                    onCancel: { cancelEdit() }
                )
                .padding(.horizontal, 5)
                .padding(.vertical, 3)
                .frame(minWidth: 48, maxWidth: 104, alignment: .leading)
                .background(TeColor.canvas)
                .overlay(Rectangle().strokeBorder(TeColor.accent(), lineWidth: 1))
            } else {
                Text(displayText)
                    .font(font)
                    .foregroundStyle(disabled ? TeColor.dim : color)
                    .lineLimit(1)
                    .fixedSize()
                    .padding(.horizontal, 4)
                    .padding(.vertical, 2)
                    .background(hovering && !disabled ? TeColor.sel : Color.clear)
                    .overlay(Rectangle().strokeBorder(hovering && !disabled ? TeColor.faint : Color.clear, lineWidth: 1))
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
                                if !wasDrag {
                                    if NSEvent.modifierFlags.contains(.option) {
                                        onBeginUndo()
                                        onReset()
                                    } else {
                                        beginEdit()
                                    }
                                }
                            }
                    )
                    .contextMenu {
                        Button("Edit Value") { beginEdit() }
                        Button("Reset to Default") {
                            onBeginUndo()
                            onReset()
                        }
                    }
                    .help("Click to type · Drag or scroll to change · ⌥-click to reset")
            }
        }
    }

    private func beginEdit() {
        guard !disabled else { return }
        draft = editInitialText
        editing = true
    }

    private func commitEdit() {
        guard editing else { return }
        editing = false
        if let v = TeFormat.parseNumber(draft) {
            onBeginUndo()
            onCommitNumber(v)
        }
    }

    private func cancelEdit() {
        editing = false
    }
}

// MARK: - Master Track Slider

struct TeTrackSlider: View {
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
                Rectangle().fill(TeColor.faint).frame(height: 2)
                Rectangle()
                    .fill(disabled ? TeColor.dim : TeColor.mid)
                    .frame(width: barW, height: 2)
                    .offset(x: leftFrac * w)
                Rectangle()
                    .fill(disabled ? TeColor.dim : TeColor.text)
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

struct TeSegmentedSlider: View {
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
        GeometryReader { geo in
            let w = geo.size.width
            HStack(spacing: 2) {
                ForEach(0..<segments, id: \.self) { i in
                    let isLit = i < lit
                    let segColor: Color = {
                        if !isLit { return TeColor.meterOff }
                        if muted || disabled { return TeColor.faint }
                        if let amberFromIndex, i >= amberFromIndex { return TeColor.over }
                        return color
                    }()
                    Rectangle()
                        .fill(segColor)
                        .frame(maxWidth: .infinity)
                        .frame(height: height)
                    if tickAtIndex == i {
                        Rectangle()
                            .fill(Color(hex: 0x7E7E85))
                            .frame(width: 2, height: height + 10)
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
        .frame(height: tickAtIndex != nil ? height + 12 : height + 8)
        .help("Drag or scroll to change\nDouble-click to reset")
    }
}

// MARK: - Custom Borderless Dropdown (NSPanel + Full Keyboard Navigation)

struct TeDropdownItem: Identifiable, Hashable {
    var id: String { "\(isHeader ? "H:" : "")\(value):\(label)" }
    var label: String
    var value: String
    var description: String? = nil
    var note: String? = nil
    var isHeader: Bool = false
    var isSelected: Bool = false
    var disabled: Bool = false

    static func group(_ title: String) -> TeDropdownItem {
        TeDropdownItem(label: title, value: "__group_\(title)", isHeader: true, disabled: true)
    }
}

@MainActor
final class TeDropdownCoordinator {
    static let shared = TeDropdownCoordinator()
    private var panel: NSPanel?
    private var localMonitor: Any?
    private var globalMonitor: Any?
    private var deactivateObserver: NSObjectProtocol?
    private var previousFirstResponder: NSResponder?
    private var hostWindow: NSWindow?
    private var activeAnchorRect: NSRect?

    func dismiss() {
        if let m = localMonitor { NSEvent.removeMonitor(m); localMonitor = nil }
        if let m = globalMonitor { NSEvent.removeMonitor(m); globalMonitor = nil }
        if let observer = deactivateObserver {
            NotificationCenter.default.removeObserver(observer)
            deactivateObserver = nil
        }
        panel?.close()
        panel = nil
        if let win = hostWindow, let prev = previousFirstResponder {
            win.makeFirstResponder(prev)
        }
        previousFirstResponder = nil
        hostWindow = nil
        activeAnchorRect = nil
    }

    func show(
        anchorRectInScreen: NSRect,
        hostWindow: NSWindow?,
        title: String,
        items: [TeDropdownItem],
        width: CGFloat = 240,
        labelColumnWidth: CGFloat? = nil,
        useCheckmark: Bool = false,
        footerText: String? = nil,
        onSelect: @escaping (String) -> Void
    ) {
        dismiss()
        self.hostWindow = hostWindow
        self.previousFirstResponder = hostWindow?.firstResponder
        self.activeAnchorRect = anchorRectInScreen

        let controller = DropdownListController(
            title: title,
            items: items,
            width: width,
            labelColumnWidth: labelColumnWidth,
            useCheckmark: useCheckmark,
            footerText: footerText
        ) { [weak self] val in
            self?.dismiss()
            onSelect(val)
        }
        let panelHeight = controller.preferredHeight
        let panelWidth = max(width, controller.preferredWidth)

        let screenFrame = (hostWindow?.screen ?? NSScreen.main)?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)
        var x = anchorRectInScreen.minX
        if x + panelWidth > screenFrame.maxX - 8 {
            x = max(screenFrame.minX + 8, screenFrame.maxX - panelWidth - 8)
        }
        x = max(screenFrame.minX + 8, x)

        let belowSpace = anchorRectInScreen.minY - screenFrame.minY - 8
        let aboveSpace = screenFrame.maxY - anchorRectInScreen.maxY - 8
        let y: CGFloat
        if panelHeight <= belowSpace || belowSpace >= aboveSpace {
            y = max(screenFrame.minY + 8, anchorRectInScreen.minY - panelHeight - 4)
        } else {
            y = min(screenFrame.maxY - panelHeight - 8, anchorRectInScreen.maxY + 4)
        }

        let p = NSPanel(
            contentRect: NSRect(x: x, y: y, width: panelWidth, height: panelHeight),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        p.isOpaque = true
        p.backgroundColor = .black
        p.hasShadow = true
        p.level = .popUpMenu
        p.hidesOnDeactivate = true
        p.appearance = NSAppearance(named: .darkAqua)
        let root = TeDropdownListView(controller: controller)
            .frame(width: panelWidth, height: panelHeight)
        let hostView = NSHostingView(rootView: root)
        hostView.frame = NSRect(x: 0, y: 0, width: panelWidth, height: panelHeight)
        p.contentView = hostView
        p.setFrame(NSRect(x: x, y: y, width: panelWidth, height: panelHeight), display: true)
        p.orderFront(nil)
        self.panel = p
        deactivateObserver = NotificationCenter.default.addObserver(
            forName: NSApplication.willResignActiveNotification, object: NSApp, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.dismiss() }
        }

        localMonitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .leftMouseDown, .rightMouseDown]) { [weak self] ev in
            guard let self, let panel = self.panel else { return ev }
            if ev.type == .leftMouseDown || ev.type == .rightMouseDown {
                let loc = ev.window == nil ? ev.locationInWindow : ev.window!.convertPoint(toScreen: ev.locationInWindow)
                if !panel.frame.contains(loc) {
                    let clickedAnchor = ev.type == .leftMouseDown && (self.activeAnchorRect?.contains(loc) ?? false)
                    self.dismiss()
                    if clickedAnchor {
                        return nil
                    }
                }
                return ev
            }
            if controller.handleKey(ev) {
                return nil
            }
            if ev.keyCode == 53 { // Esc
                self.dismiss()
                return nil
            }
            return ev
        }
        globalMonitor = NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) { [weak self] _ in
            Task { @MainActor in self?.dismiss() }
        }
    }
}

@MainActor
@Observable
final class DropdownListController {
    let title: String
    let items: [TeDropdownItem]
    let width: CGFloat
    let labelColumnWidth: CGFloat?
    let useCheckmark: Bool
    let footerText: String?
    let onSelect: (String) -> Void
    var focusedIndex: Int?
    var scrollTick: Int = 0
    private var typeAhead = ""
    private var typeAheadTime = Date.distantPast

    init(
        title: String,
        items: [TeDropdownItem],
        width: CGFloat,
        labelColumnWidth: CGFloat? = nil,
        useCheckmark: Bool = false,
        footerText: String? = nil,
        onSelect: @escaping (String) -> Void
    ) {
        self.title = title
        self.items = items
        self.width = width
        self.labelColumnWidth = labelColumnWidth
        self.useCheckmark = useCheckmark
        self.footerText = footerText
        self.onSelect = onSelect
        self.focusedIndex = items.firstIndex(where: { $0.isSelected && !$0.disabled && !$0.isHeader })
            ?? items.firstIndex(where: { !$0.disabled && !$0.isHeader })
    }

    var selectableIndices: [Int] {
        items.indices.filter { !items[$0].disabled && !items[$0].isHeader }
    }

    var preferredWidth: CGFloat { width }

    var preferredHeight: CGFloat {
        let rowsH = items.reduce(CGFloat(0)) { acc, it in
            if it.isHeader { return acc + (it.label.isEmpty ? 9 : 22) }
            return acc + 26
        }
        let footH: CGFloat = footerText != nil ? 44 : 0
        return min(340, 26 + rowsH + footH + 10)
    }

    func move(_ delta: Int) {
        let indices = selectableIndices
        guard !indices.isEmpty else { return }
        if let cur = focusedIndex, let pos = indices.firstIndex(of: cur) {
            focusedIndex = indices[min(max(pos + delta, 0), indices.count - 1)]
        } else {
            focusedIndex = indices[0]
        }
        scrollTick &+= 1
    }

    func handleKey(_ ev: NSEvent) -> Bool {
        switch ev.keyCode {
        case 125: move(1); return true // Down
        case 126: move(-1); return true // Up
        case 115: focusedIndex = selectableIndices.first; scrollTick &+= 1; return true // Home
        case 119: focusedIndex = selectableIndices.last; scrollTick &+= 1; return true // End
        case 36, 76, 49: // Return / Enter / Space
            if let idx = focusedIndex, !items[idx].disabled, !items[idx].isHeader {
                onSelect(items[idx].value)
            }
            return true
        case 48: // Tab
            TeDropdownCoordinator.shared.dismiss()
            return false
        case 53: // Esc
            TeDropdownCoordinator.shared.dismiss()
            return true
        default:
            guard let chars = ev.charactersIgnoringModifiers?.lowercased(),
                  chars.count == 1,
                  chars.rangeOfCharacter(from: .whitespacesAndNewlines) == nil,
                  !ev.modifierFlags.contains(.command) else {
                return false
            }
            let now = Date()
            typeAhead = now.timeIntervalSince(typeAheadTime) < 0.7 ? typeAhead + chars : chars
            typeAheadTime = now
            let indices = selectableIndices
            guard !indices.isEmpty else { return true }
            let startPos = focusedIndex.flatMap { indices.firstIndex(of: $0) } ?? -1
            let wrapped = Array(indices.dropFirst(startPos + 1)) + Array(indices.prefix(startPos + 1))
            if let match = wrapped.first(where: { items[$0].label.lowercased().hasPrefix(typeAhead) }) {
                focusedIndex = match
                scrollTick &+= 1
            }
            return true
        }
    }
}

private struct TeDropdownListView: View {
    @Bindable var controller: DropdownListController

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(controller.title)
                .font(TeFont.body)
                .foregroundStyle(TeColor.dim)
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
            ScrollViewReader { proxy in
                ScrollView(.vertical, showsIndicators: true) {
                    VStack(alignment: .leading, spacing: 0) {
                        ForEach(Array(controller.items.enumerated()), id: \.offset) { idx, item in
                            if item.isHeader {
                                if item.label.isEmpty {
                                    Rectangle().fill(TeColor.line).frame(height: 1).padding(.vertical, 4)
                                } else {
                                    Text(item.label)
                                        .font(TeFont.body)
                                        .foregroundStyle(TeColor.dim)
                                        .padding(.horizontal, 10)
                                        .padding(.top, 8)
                                        .padding(.bottom, 2)
                                }
                            } else {
                                let focused = controller.focusedIndex == idx
                                Button {
                                    if !item.disabled { controller.onSelect(item.value) }
                                } label: {
                                    HStack(spacing: 10) {
                                        if controller.useCheckmark {
                                            Canvas { ctx, _ in
                                                guard item.isSelected else { return }
                                                var p = Path()
                                                p.move(to: CGPoint(x: 1, y: 4))
                                                p.addLine(to: CGPoint(x: 4, y: 7))
                                                p.addLine(to: CGPoint(x: 9, y: 1))
                                                ctx.stroke(p, with: .color(TeColor.text), lineWidth: 1.5)
                                            }
                                            .frame(width: 10, height: 8)
                                        } else {
                                            Circle()
                                                .fill(item.isSelected ? TeColor.text : Color.clear)
                                                .frame(width: 7, height: 7)
                                        }
                                        if let colW = controller.labelColumnWidth {
                                            Text(item.label)
                                                .font(TeFont.body)
                                                .foregroundStyle(item.disabled ? TeColor.dim : TeColor.text)
                                                .lineLimit(1)
                                                .frame(width: colW, alignment: .leading)
                                        } else {
                                            Text(item.label)
                                                .font(TeFont.body)
                                                .foregroundStyle(item.disabled ? TeColor.dim : TeColor.text)
                                                .lineLimit(1)
                                        }
                                        if let desc = item.description, !desc.isEmpty {
                                            Text(desc)
                                                .font(TeFont.body)
                                                .foregroundStyle(TeColor.dim)
                                                .lineLimit(1)
                                        }
                                        Spacer(minLength: 10)
                                        if let note = item.note, !note.isEmpty {
                                            Text(note)
                                                .font(TeFont.body)
                                                .foregroundStyle(TeColor.dim)
                                                .lineLimit(1)
                                        }
                                    }
                                    .padding(.horizontal, 10)
                                    .frame(height: 26)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .background(focused ? Color(hex: 0x202024) : Color.clear)
                                    .overlay(
                                        focused ? Rectangle().strokeBorder(TeColor.text, lineWidth: 1) : nil
                                    )
                                    .contentShape(Rectangle())
                                }
                                .buttonStyle(.plain)
                                .disabled(item.disabled)
                                .onHover { inside in
                                    if inside && !item.disabled { controller.focusedIndex = idx }
                                }
                                .id(idx)
                            }
                        }
                    }
                    .padding(4)
                }
                .onChange(of: controller.scrollTick) { _, _ in
                    if let idx = controller.focusedIndex { proxy.scrollTo(idx) }
                }
                .onAppear {
                    if let idx = controller.focusedIndex { proxy.scrollTo(idx, anchor: .center) }
                }
            }
            if let footer = controller.footerText, !footer.isEmpty {
                Rectangle().fill(TeColor.line).frame(height: 1)
                Text(footer)
                    .font(TeFont.body)
                    .foregroundStyle(TeColor.dim)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 8)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(TeColor.canvas)
        .overlay(Rectangle().strokeBorder(Color(hex: 0x3A3A40), lineWidth: 1))
    }
}

final class TeAnchorRef {
    weak var view: NSView?

    @MainActor
    func screenRect() -> (NSRect, NSWindow?) {
        guard let v = view, let w = v.window else { return (.zero, nil) }
        let inWin = v.convert(v.bounds, to: nil)
        return (w.convertToScreen(inWin), w)
    }
}

struct TeDropdownButton<Label: View>: View {
    var title: String
    var items: () -> [TeDropdownItem]
    var width: CGFloat? = nil
    var small: Bool = false
    var menuWidth: CGFloat = 240
    var disabled: Bool = false
    var helpText: String = ""
    var onSelect: (String) -> Void
    @ViewBuilder var label: () -> Label

    @State private var anchor = TeAnchorRef()
    @State private var hovering = false

    var body: some View {
        Button {
            guard !disabled else { return }
            let (rect, win) = anchor.screenRect()
            TeDropdownCoordinator.shared.show(
                anchorRectInScreen: rect,
                hostWindow: win,
                title: title,
                items: items(),
                width: menuWidth,
                onSelect: onSelect
            )
        } label: {
            HStack(spacing: 6) {
                label()
                TePictogram(kind: .caret, color: TeColor.dim)
            }
            .foregroundStyle(disabled ? TeColor.dim : TeColor.text)
            .padding(.horizontal, small ? 8 : 10)
            .frame(width: width, height: small ? 22 : 26)
            .contentShape(Rectangle())
            .overlay(Rectangle().strokeBorder(hovering && !disabled ? TeColor.dim : TeColor.faint, lineWidth: 1))
        }
        .buttonStyle(.plain)
        .disabled(disabled)
        .opacity(disabled ? 0.45 : 1)
        .onHover { hovering = $0 }
        .help(helpText)
        .background(TeWindowRectReader(anchor: anchor))
    }
}

struct TeWindowRectReader: NSViewRepresentable {
    var anchor: TeAnchorRef

    func makeNSView(context: Context) -> NSView {
        let v = RectProbeView()
        anchor.view = v
        return v
    }

    func updateNSView(_ nsView: NSView, context: Context) {
        anchor.view = nsView
    }

    final class RectProbeView: NSView {}
}
