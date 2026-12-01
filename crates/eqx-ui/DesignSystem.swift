import AppKit
import SwiftUI

enum Palette {
    static let graphBackground = Color(nsColor: .controlBackgroundColor)
    static let grid = Color.primary.opacity(0.07)
    static let gridStrong = Color.primary.opacity(0.16)
    static let axisLabel = Color.secondary
    static let spectrum = Color.primary.opacity(0.10)
    static let spectrumLine = Color.primary.opacity(0.22)
    static let correction = Color.secondary
    static let warning = Color(nsColor: .systemOrange)
    static let clip = Color(nsColor: .systemRed)
}

enum SoundMode: String, CaseIterable, Identifiable {
    case simple = "Simple"
    case graphic = "Graphic"
    case parametric = "Parametric"
    var id: String { rawValue }
}

enum Page: String, CaseIterable, Identifiable {
    case sound, effects, headphones, apps
    var id: String { rawValue }

    var title: String {
        switch self {
        case .sound: return "Sound"
        case .effects: return "Effects"
        case .headphones: return "Headphones & Outputs"
        case .apps: return "App Volume"
        }
    }

    var symbol: String {
        switch self {
        case .sound: return "slider.vertical.3"
        case .effects: return "wand.and.stars"
        case .headphones: return "headphones"
        case .apps: return "speaker.wave.2"
        }
    }
}

func formatHz(_ f: Double) -> String {
    if f >= 10_000 { return String(format: "%.1f kHz", f / 1000) }
    if f >= 1000 { return String(format: "%.2f kHz", f / 1000) }
    return String(format: "%.0f Hz", f)
}

func formatHzShort(_ f: Double) -> String {
    f >= 1000 ? (f.truncatingRemainder(dividingBy: 1000) == 0 ? "\(Int(f / 1000))k" : String(format: "%.1fk", f / 1000)) : "\(Int(f))"
}

func formatDb(_ v: Double, digits: Int = 1) -> String {
    let s = String(format: "%+.\(digits)f dB", v)
    return s == String(format: "-%.\(digits)f dB", 0.0) ? String(format: "%.\(digits)f dB", 0.0) : s
}

extension Comparable {
    func clamped(to r: ClosedRange<Self>) -> Self { min(max(self, r.lowerBound), r.upperBound) }
}

extension FilterType {
    var label: String {
        switch self {
        case .Peak: return "Bell"
        case .LowShelf: return "Low shelf"
        case .HighShelf: return "High shelf"
        case .LowPass: return "Low-pass (cuts highs)"
        case .HighPass: return "High-pass (cuts lows)"
        case .BandPass: return "Band-pass"
        case .Notch: return "Notch"
        case .AllPass: return "All-pass"
        case .TiltShelf: return "Tilt"
        }
    }

    var shortLabel: String {
        switch self {
        case .Peak: return "Bell"
        case .LowShelf: return "Low shelf"
        case .HighShelf: return "High shelf"
        case .LowPass: return "Low-pass"
        case .HighPass: return "High-pass"
        case .BandPass: return "Band-pass"
        case .Notch: return "Notch"
        case .AllPass: return "All-pass"
        case .TiltShelf: return "Tilt"
        }
    }

    var hasGain: Bool {
        switch self {
        case .Peak, .LowShelf, .HighShelf, .TiltShelf: return true
        default: return false
        }
    }

    static let common: [FilterType] = [.Peak, .LowShelf, .HighShelf, .HighPass, .LowPass, .Notch]
    static let advanced: [FilterType] = [.BandPass, .AllPass, .TiltShelf]
}

extension ChannelMode {
    var label: String {
        switch self {
        case .Stereo: return "Both channels"
        case .Left: return "Left only"
        case .Right: return "Right only"
        case .Mid: return "Mid (center)"
        case .Side: return "Side (edges)"
        }
    }
}

struct ScrollWheelModifier: ViewModifier {
    var onScroll: (Double) -> Void
    @State private var hovering = false
    @State private var monitor: Any?

    func body(content: Content) -> some View {
        content
            .onHover { inside in
                hovering = inside
                if inside { install() } else { remove() }
            }
            .onDisappear { remove() }
    }

    private func install() {
        guard monitor == nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { event in
            guard hovering else { return event }
            let dy = Double(event.scrollingDeltaY)
            if abs(dy) > 0.001 {
                onScroll(event.hasPreciseScrollingDeltas ? dy / 8 : dy)
                return nil
            }
            return event
        }
    }

    private func remove() {
        if let m = monitor { NSEvent.removeMonitor(m) }
        monitor = nil
    }
}

extension View {
    func onScrollWheel(perform: @escaping (Double) -> Void) -> some View {
        modifier(ScrollWheelModifier(onScroll: perform))
    }
}

/// Two thin output bars plus a clip light. Click clears the clip latch.
struct OutputMeter: View {
    @Bindable var store: EqxStore

    var body: some View {
        HStack(spacing: 6) {
            VStack(spacing: 2) {
                bar(store.peakOutL)
                bar(store.peakOutR)
            }
            .frame(width: 54)
            Circle()
                .fill(store.clipL || store.clipR ? Palette.clip : Color.primary.opacity(0.15))
                .frame(width: 7, height: 7)
        }
        .contentShape(Rectangle())
        .onTapGesture { store.clearClip() }
        .help(store.clipL || store.clipR ? "Output clipped. Lower the preamp or turn on Auto preamp. Click to reset." : "Output level")
        .accessibilityElement()
        .accessibilityLabel("Output level")
        .accessibilityValue(store.clipL || store.clipR ? "Clipping" : String(format: "%.0f dB", max(store.peakOutL, store.peakOutR)))
    }

    private func bar(_ db: Double) -> some View {
        GeometryReader { geo in
            let frac = ((db + 60) / 60).clamped(to: 0...1)
            ZStack(alignment: .leading) {
                Capsule().fill(Color.primary.opacity(0.12))
                Capsule()
                    .fill(db > -1 ? Palette.clip : (db > -9 ? Color(nsColor: .systemYellow) : Color(nsColor: .systemGreen)))
                    .frame(width: geo.size.width * frac)
            }
        }
        .frame(height: 3)
    }
}

/// Text field that edits a number and commits on return or focus loss.
struct NumberField: View {
    var value: Double
    var format: (Double) -> String
    var parse: (String) -> Double?
    var width: CGFloat = 80
    var onCommit: (Double) -> Void

    @State private var text = ""
    @FocusState private var focused: Bool

    var body: some View {
        TextField("", text: $text)
            .textFieldStyle(.roundedBorder)
            .multilineTextAlignment(.trailing)
            .monospacedDigit()
            .frame(width: width)
            .focused($focused)
            .onAppear { text = format(value) }
            .onChange(of: value) { _, v in if !focused { text = format(v) } }
            .onChange(of: focused) { _, f in if !f { commit() } }
            .onSubmit { commit() }
    }

    private func commit() {
        if let v = parse(text) { onCommit(v) }
        text = format(value)
    }
}

func parseNumber(_ s: String) -> Double? {
    let cleaned = s.lowercased()
        .replacingOccurrences(of: "db", with: "")
        .replacingOccurrences(of: "hz", with: "")
        .replacingOccurrences(of: "%", with: "")
        .replacingOccurrences(of: ",", with: ".")
        .trimmingCharacters(in: .whitespaces)
    if cleaned.hasSuffix("k"), let v = Double(cleaned.dropLast().trimmingCharacters(in: .whitespaces)) { return v * 1000 }
    return Double(cleaned)
}

/// Label on the left, switch aligned to the trailing edge.
struct SwitchRow<Label: View>: View {
    @Binding var isOn: Bool
    var small = false
    @ViewBuilder var label: () -> Label

    var body: some View {
        HStack(alignment: .center) {
            label()
            Spacer(minLength: 12)
            Toggle("", isOn: $isOn)
                .toggleStyle(.switch)
                .labelsHidden()
                .controlSize(small ? .small : .regular)
        }
        .accessibilityElement(children: .combine)
    }
}
