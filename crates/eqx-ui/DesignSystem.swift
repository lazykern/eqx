import AppKit
import SwiftUI

enum StudioTheme {
    static let bg = Color(red: 0.043, green: 0.051, blue: 0.071)         // #0B0D12
    static let canvasBg = Color(red: 0.031, green: 0.039, blue: 0.059)   // #080A0F
    static let railBg = Color(red: 0.055, green: 0.067, blue: 0.094)     // #0E1118
    static let surface = Color(red: 0.075, green: 0.090, blue: 0.125)    // #131720
    static let elevated = Color(red: 0.106, green: 0.129, blue: 0.188)   // #1B2130
    static let border = Color.white.opacity(0.08)
    static let borderStrong = Color.white.opacity(0.16)
    static let cyan = Color(red: 0.220, green: 0.741, blue: 0.973)       // #38BDF8
    static let indigo = Color(red: 0.506, green: 0.549, blue: 0.973)     // #818CF8
    static let amber = Color(red: 0.961, green: 0.620, blue: 0.043)      // #F59E0B
    static let emerald = Color(red: 0.063, green: 0.725, blue: 0.506)    // #10B981
    static let coral = Color(red: 0.957, green: 0.247, blue: 0.369)      // #F43F5E
    static let textPrimary = Color(red: 0.945, green: 0.961, blue: 0.976) // #F1F5F9
    static let textSecondary = Color(red: 0.580, green: 0.639, blue: 0.722) // #94A3B8
    static let textMuted = Color(red: 0.392, green: 0.455, blue: 0.545)  // #64748B
}

enum VisualizerStyle: String, CaseIterable, Identifiable {
    case smoothSpline = "Spline"
    case ledBars = "LED"
    case ribbon = "Ribbon"
    case off = "Off"
    var id: String { rawValue }
}

enum EqMode: String, CaseIterable, Identifiable {
    case easy = "Easy"
    case graphic = "Graphic"
    case parametric = "Parametric"
    var id: String { rawValue }
}

func musicalNote(for freq: Double) -> String {
    guard freq > 10.0 else { return "" }
    let names = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"]
    let midi = Int((69.0 + 12.0 * log2(freq / 440.0)).rounded())
    let noteIdx = ((midi % 12) + 12) % 12
    let octave = (midi / 12) - 1
    return "\(names[noteIdx])\(octave)"
}

func formatFreq(_ freq: Double) -> String {
    freq >= 1000.0 ? String(format: "%.2f kHz", freq / 1000.0) : String(format: "%.0f Hz", freq)
}

struct ScrollWheelModifier: ViewModifier {
    var consume: Bool = true
    var onScroll: (Double) -> Void

    @State private var hovering = false
    @State private var monitor: Any? = nil

    func body(content: Content) -> some View {
        content
            .onHover { inside in
                hovering = inside
                if inside {
                    installMonitor()
                } else {
                    removeMonitor()
                }
            }
            .onDisappear {
                hovering = false
                removeMonitor()
            }
    }

    private func installMonitor() {
        guard monitor == nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { event in
            guard hovering else { return event }
            let dy = Double(event.scrollingDeltaY)
            if abs(dy) > 0.001 {
                onScroll(dy)
                return consume ? nil : event
            }
            return event
        }
    }

    private func removeMonitor() {
        if let m = monitor {
            NSEvent.removeMonitor(m)
            monitor = nil
        }
    }
}

extension View {
    func onScrollWheel(consume: Bool = true, perform: @escaping (Double) -> Void) -> some View {
        modifier(ScrollWheelModifier(consume: consume, onScroll: perform))
    }

    func studioCard(cornerRadius: CGFloat = 12, padding: CGFloat = 12, elevated: Bool = false) -> some View {
        self
            .padding(padding)
            .background(
                RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                    .fill(elevated ? StudioTheme.elevated : StudioTheme.surface)
            )
            .overlay(
                RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                    .stroke(StudioTheme.border, lineWidth: 1)
            )
    }
}

struct StudioKnob: View {
    var title: String
    var value: Double
    var range: ClosedRange<Double>
    var defaultValue: Double
    var unit: String = ""
    var accent: Color = StudioTheme.cyan
    var size: CGFloat = 52
    var formatString: String = "%.1f"
    var onBeginEdit: () -> Void
    var onChange: (Double) -> Void

    @State private var dragStartVal: Double? = nil

    private var norm: Double {
        let span = max(range.upperBound - range.lowerBound, 1e-6)
        return ((value - range.lowerBound) / span).clamped(to: 0.0...1.0)
    }

    var body: some View {
        VStack(spacing: 5) {
            ZStack {
                Circle()
                    .fill(StudioTheme.canvasBg)
                    .frame(width: size, height: size)
                    .overlay(Circle().stroke(StudioTheme.border, lineWidth: 1))

                // Background arc (270 degrees, gap at bottom)
                Circle()
                    .trim(from: 0.125, to: 0.875)
                    .stroke(Color.white.opacity(0.08), style: StrokeStyle(lineWidth: 3.5, lineCap: .round))
                    .rotationEffect(.degrees(90))
                    .frame(width: size - 8, height: size - 8)

                // Active value arc
                Circle()
                    .trim(from: 0.125, to: 0.125 + 0.75 * norm)
                    .stroke(accent, style: StrokeStyle(lineWidth: 3.5, lineCap: .round))
                    .rotationEffect(.degrees(90))
                    .frame(width: size - 8, height: size - 8)
                    .shadow(color: accent.opacity(0.45), radius: 4)

                // Pointer dot
                let angleDeg = 135.0 + norm * 270.0
                let rad = angleDeg * .pi / 180.0
                let r = (size - 20) * 0.5
                Circle()
                    .fill(StudioTheme.textPrimary)
                    .frame(width: 4.5, height: 4.5)
                    .offset(x: CGFloat(cos(rad)) * r, y: CGFloat(sin(rad)) * r)

                Text(formattedValue)
                    .font(.system(size: size >= 60 ? 11 : 9.5, weight: .semibold, design: .monospaced))
                    .foregroundStyle(StudioTheme.textPrimary)
            }
            .contentShape(Circle())
            .onTapGesture(count: 2) {
                onBeginEdit()
                onChange(defaultValue.clamped(to: range))
            }
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { val in
                        if dragStartVal == nil {
                            dragStartVal = value
                            onBeginEdit()
                        }
                        let base = dragStartVal ?? value
                        let fine = NSEvent.modifierFlags.contains(.option) ? 0.25 : 1.0
                        let span = range.upperBound - range.lowerBound
                        let delta = (-Double(val.translation.height) / 140.0) * span * fine
                        onChange((base + delta).clamped(to: range))
                    }
                    .onEnded { _ in
                        dragStartVal = nil
                    }
            )
            .onScrollWheel { dy in
                onBeginEdit()
                let fine = NSEvent.modifierFlags.contains(.option) ? 0.25 : 1.0
                let span = range.upperBound - range.lowerBound
                let next = (value + (dy * 0.008 * span * fine)).clamped(to: range)
                onChange(next)
            }

            if !title.isEmpty {
                Text(title)
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(StudioTheme.textSecondary)
                    .lineLimit(1)
            }
        }
    }

    private var formattedValue: String {
        let num = String(format: formatString, value)
        return unit.isEmpty ? num : "\(num)\(unit)"
    }
}

struct StudioHorizontalSlider: View {
    var value: Double
    var range: ClosedRange<Double>
    var defaultValue: Double? = nil
    var bipolar: Bool = false
    var accent: Color = StudioTheme.cyan
    var height: CGFloat = 18
    var onBeginEdit: () -> Void
    var onChange: (Double) -> Void

    @State private var dragging = false

    private var norm: Double {
        let span = max(range.upperBound - range.lowerBound, 1e-6)
        return ((value - range.lowerBound) / span).clamped(to: 0.0...1.0)
    }

    var body: some View {
        GeometryReader { geo in
            let w = max(geo.size.width, 1)
            let knobX = CGFloat(norm) * w
            let centerNorm = ((0.0 - range.lowerBound) / max(range.upperBound - range.lowerBound, 1e-6)).clamped(to: 0.0...1.0)
            let centerX = CGFloat(centerNorm) * w

            ZStack(alignment: .leading) {
                Capsule()
                    .fill(StudioTheme.canvasBg)
                    .frame(height: 6)
                    .overlay(Capsule().stroke(StudioTheme.border, lineWidth: 0.75))

                if bipolar {
                    let startX = min(centerX, knobX)
                    let barW = abs(knobX - centerX)
                    Capsule()
                        .fill(accent)
                        .frame(width: max(barW, 2), height: 6)
                        .offset(x: startX)
                        .shadow(color: accent.opacity(0.4), radius: 3)
                } else {
                    Capsule()
                        .fill(LinearGradient(colors: [accent.opacity(0.7), accent], startPoint: .leading, endPoint: .trailing))
                        .frame(width: max(knobX, 2), height: 6)
                }

                Circle()
                    .fill(StudioTheme.textPrimary)
                    .frame(width: 12, height: 12)
                    .shadow(color: accent.opacity(dragging ? 0.8 : 0.35), radius: dragging ? 5 : 2)
                    .offset(x: (knobX - 6).clamped(to: 0...max(w - 12, 0)))
            }
            .frame(height: height)
            .contentShape(Rectangle())
            .onTapGesture(count: 2) {
                if let def = defaultValue {
                    onBeginEdit()
                    onChange(def.clamped(to: range))
                }
            }
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { val in
                        if !dragging {
                            dragging = true
                            onBeginEdit()
                        }
                        let t = Double(val.location.x / w).clamped(to: 0.0...1.0)
                        let next = range.lowerBound + t * (range.upperBound - range.lowerBound)
                        onChange(next.clamped(to: range))
                    }
                    .onEnded { _ in
                        dragging = false
                    }
            )
            .onScrollWheel(consume: false) { dy in
                onBeginEdit()
                let span = range.upperBound - range.lowerBound
                let next = (value + dy * 0.006 * span).clamped(to: range)
                onChange(next)
            }
        }
        .frame(height: height)
    }
}

struct StudioVerticalFader: View {
    var freq: Double
    var gainDb: Double
    var dbRange: Double
    var enabled: Bool
    var onToggle: (Bool) -> Void
    var onBeginEdit: () -> Void
    var onChange: (Double) -> Void

    @State private var dragging = false

    private var freqLabel: String {
        freq >= 1000 ? String(format: "%.0fk", freq / 1000.0) : String(format: "%.0f", freq)
    }

    var body: some View {
        VStack(spacing: 6) {
            Text(String(format: "%+.1f", gainDb))
                .font(.system(size: 10, weight: .semibold, design: .monospaced))
                .foregroundStyle(abs(gainDb) > 0.05 && enabled ? StudioTheme.cyan : StudioTheme.textSecondary)
                .frame(width: 42)

            GeometryReader { geo in
                let h = max(geo.size.height, 1)
                let midY = h * 0.5
                let clamped = gainDb.clamped(to: -dbRange...dbRange)
                let norm = (clamped + dbRange) / (2.0 * dbRange)
                let thumbY = h * CGFloat(1.0 - norm)
                let fillTop = min(midY, thumbY)
                let fillHeight = abs(thumbY - midY)

                ZStack {
                    // Subtle center-zero ticks
                    ForEach([-0.5, 0.0, 0.5], id: \.self) { frac in
                        Rectangle()
                            .fill(frac == 0 ? StudioTheme.borderStrong : StudioTheme.border)
                            .frame(width: 24, height: frac == 0 ? 1.5 : 1)
                            .position(x: geo.size.width * 0.5, y: h * CGFloat(0.5 - frac * 0.85))
                    }

                    // Track well
                    Capsule()
                        .fill(StudioTheme.canvasBg)
                        .frame(width: 8, height: h)
                        .overlay(Capsule().stroke(StudioTheme.border, lineWidth: 0.75))

                    // Center-zero bipolar glow bar
                    if fillHeight > 1 {
                        RoundedRectangle(cornerRadius: 3)
                            .fill(enabled ? StudioTheme.cyan : StudioTheme.textMuted)
                            .frame(width: 6, height: fillHeight)
                            .position(x: geo.size.width * 0.5, y: fillTop + fillHeight * 0.5)
                            .shadow(color: (enabled ? StudioTheme.cyan : Color.clear).opacity(0.45), radius: 4)
                    }

                    // Fader cap
                    RoundedRectangle(cornerRadius: 4, style: .continuous)
                        .fill(enabled ? StudioTheme.textPrimary : StudioTheme.textMuted)
                        .frame(width: 22, height: 10)
                        .overlay(
                            Rectangle()
                                .fill(StudioTheme.bg)
                                .frame(width: 12, height: 1.5)
                        )
                        .shadow(color: Color.black.opacity(0.5), radius: 2)
                        .position(x: geo.size.width * 0.5, y: thumbY.clamped(to: 5...max(h - 5, 5)))
                }
                .contentShape(Rectangle())
                .onTapGesture(count: 2) {
                    onBeginEdit()
                    onChange(0.0)
                }
                .gesture(
                    DragGesture(minimumDistance: 0)
                        .onChanged { val in
                            if !dragging {
                                dragging = true
                                onBeginEdit()
                            }
                            let n = 1.0 - Double(val.location.y / h).clamped(to: 0.0...1.0)
                            let g = ((n * 2.0 - 1.0) * dbRange * 2.0).rounded() / 2.0
                            onChange(g.clamped(to: -dbRange...dbRange))
                        }
                        .onEnded { _ in dragging = false }
                )
                .onScrollWheel { dy in
                    onBeginEdit()
                    let step = dy > 0 ? 0.5 : -0.5
                    let next = (gainDb + step).clamped(to: -dbRange...dbRange)
                    onChange(next)
                }
            }
            .frame(width: 36, height: 140)

            Button {
                onToggle(!enabled)
            } label: {
                Circle()
                    .fill(enabled ? StudioTheme.emerald : StudioTheme.textMuted.opacity(0.35))
                    .frame(width: 8, height: 8)
            }
            .buttonStyle(.plain)
            .help(enabled ? "Disable band" : "Enable band")

            Text(freqLabel)
                .font(.system(size: 10, weight: .medium, design: .monospaced))
                .foregroundStyle(StudioTheme.textSecondary)
        }
        .padding(.vertical, 8)
        .padding(.horizontal, 4)
        .background(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(StudioTheme.surface.opacity(0.7))
                .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).stroke(StudioTheme.border, lineWidth: 1))
        )
    }
}

struct VerticalStereoMeterView: View {
    @Bindable var store: EqxStore

    private func rmsDb(_ lin: Double) -> Double {
        lin <= 1e-7 ? -90.0 : 20.0 * log10(lin)
    }

    private func meterColumn(_ label: String, db: Double, holdDb: Double, isGr: Bool = false) -> some View {
        let frac: CGFloat = isGr
            ? CGFloat(min(max(-db / 18.0, 0.0), 1.0))
            : CGFloat(min(max((db + 60.0) / 60.0, 0.0), 1.0))
        let holdFrac: CGFloat = isGr ? 0.0 : CGFloat(min(max((holdDb + 60.0) / 60.0, 0.0), 1.0))

        return VStack(spacing: 4) {
            GeometryReader { geo in
                let h = max(geo.size.height, 1)
                ZStack(alignment: isGr ? .top : .bottom) {
                    RoundedRectangle(cornerRadius: 3)
                        .fill(StudioTheme.canvasBg)
                        .overlay(RoundedRectangle(cornerRadius: 3).stroke(StudioTheme.border, lineWidth: 0.75))

                    if isGr {
                        RoundedRectangle(cornerRadius: 3)
                            .fill(LinearGradient(colors: [StudioTheme.amber, StudioTheme.coral], startPoint: .top, endPoint: .bottom))
                            .frame(height: max(h * frac, 0))
                    } else {
                        RoundedRectangle(cornerRadius: 3)
                            .fill(LinearGradient(
                                stops: [
                                    .init(color: StudioTheme.emerald, location: 0.0),
                                    .init(color: StudioTheme.cyan, location: 0.65),
                                    .init(color: StudioTheme.amber, location: 0.88),
                                    .init(color: StudioTheme.coral, location: 0.97),
                                ],
                                startPoint: .bottom,
                                endPoint: .top
                            ))
                            .frame(height: max(h * frac, 0))

                        if holdDb > -58 {
                            Rectangle()
                                .fill(holdDb > -1.0 ? StudioTheme.coral : StudioTheme.textPrimary)
                                .frame(height: 1.5)
                                .offset(y: -h * holdFrac + 1.5)
                        }
                    }
                }
            }
            .frame(width: 12)

            Text(label)
                .font(.system(size: 8.5, weight: .semibold, design: .monospaced))
                .foregroundStyle(StudioTheme.textSecondary)
        }
    }

    var body: some View {
        let st = store.status
        let inL = rmsDb(st?.in_l_rms ?? 0)
        let inR = rmsDb(st?.in_r_rms ?? 0)
        let outL = rmsDb(st?.out_l_rms ?? 0)
        let outR = rmsDb(st?.out_r_rms ?? 0)
        let gr = st?.limiter_gr_db ?? 0

        VStack(spacing: 8) {
            HStack {
                Text("METERS")
                    .font(.system(size: 10, weight: .bold))
                    .tracking(0.8)
                    .foregroundStyle(StudioTheme.textSecondary)
                Spacer()
                if store.clipL || store.clipR {
                    Button("CLIP") { store.clearClip() }
                        .buttonStyle(.plain)
                        .font(.system(size: 9, weight: .bold, design: .monospaced))
                        .foregroundStyle(.white)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(StudioTheme.coral, in: Capsule())
                } else {
                    Text(String(format: "%.1f", max(store.peakOutL, store.peakOutR)))
                        .font(.system(size: 10, weight: .medium, design: .monospaced))
                        .foregroundStyle(StudioTheme.textMuted)
                }
            }

            HStack(alignment: .top, spacing: 8) {
                VStack(alignment: .trailing, spacing: 0) {
                    Text("0").font(.system(size: 8, design: .monospaced)).foregroundStyle(StudioTheme.textMuted)
                    Spacer()
                    Text("-12").font(.system(size: 8, design: .monospaced)).foregroundStyle(StudioTheme.textMuted)
                    Spacer()
                    Text("-24").font(.system(size: 8, design: .monospaced)).foregroundStyle(StudioTheme.textMuted)
                    Spacer()
                    Text("-48").font(.system(size: 8, design: .monospaced)).foregroundStyle(StudioTheme.textMuted)
                }
                .padding(.bottom, 16)

                HStack(spacing: 7) {
                    meterColumn("INL", db: inL, holdDb: store.peakInL)
                    meterColumn("INR", db: inR, holdDb: store.peakInR)
                    meterColumn("OTL", db: outL, holdDb: store.peakOutL)
                    meterColumn("OTR", db: outR, holdDb: store.peakOutR)
                    meterColumn("GR", db: gr, holdDb: 0, isGr: true)
                }
            }
            .frame(maxHeight: .infinity)
        }
        .studioCard(cornerRadius: 12, padding: 10)
    }
}
