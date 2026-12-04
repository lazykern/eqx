import AppKit
import SwiftUI

enum Palette {
    static let canvas = Color(hex: 0x000000)
    static let panel = Color(hex: 0x17171A)
    static let raised = Color(hex: 0x222226)
    static let hairline = Color(hex: 0x3D3D42)
    static let ink = Color(hex: 0xF5F2EB)
    static var accent: Color { UiPrefs.shared.accentColor }
    static let graphBackground = panel
    static let grid = ink.opacity(0.07)
    static let gridStrong = ink.opacity(0.16)
    static let axisLabel = ink.opacity(0.5)
    static let spectrum = ink.opacity(0.08)
    static let spectrumLine = ink.opacity(0.2)
    static let correction = ink.opacity(0.55)
    static let warning = Color(hex: 0xFFB340)
    static let clip = warning
    static let error = Color(hex: 0xFF453A)
}

extension Color {
    init(hex: UInt32) {
        self.init(.sRGB, red: Double((hex >> 16) & 0xFF) / 255, green: Double((hex >> 8) & 0xFF) / 255, blue: Double(hex & 0xFF) / 255)
    }

    init?(hexString: String) {
        let h = hexString.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: "#", with: "")
        guard h.count == 6, let v = UInt32(h, radix: 16) else { return nil }
        self.init(hex: v)
    }

    var hexString: String {
        let c = NSColor(self).usingColorSpace(.sRGB) ?? .black
        return String(format: "#%02X%02X%02X", Int(c.redComponent * 255), Int(c.greenComponent * 255), Int(c.blueComponent * 255))
    }
}

extension Font {
    static func pixel(_ size: CGFloat) -> Font {
        PixelFont.register()
        return .custom(PixelFont.postScriptName, size: size)
    }
}

enum ColourCoding: String, CaseIterable, Sendable {
    case param, accent

    var label: String {
        switch self {
        case .param: return "Parameter colors"
        case .accent: return "Single accent"
        }
    }
}

@Observable
final class UiPrefs: @unchecked Sendable {
    static let shared = UiPrefs()

    private(set) var accent = "system"
    private(set) var colourCoding: ColourCoding = .param

    private var dir: URL {
        let home = ProcessInfo.processInfo.environment["HOME"] ?? NSHomeDirectory()
        return URL(fileURLWithPath: home).appendingPathComponent(".config/eqx")
    }
    private var url: URL { dir.appendingPathComponent("ui.toml") }

    init() { reload() }

    var accentColor: Color {
        Color(hexString: accent) ?? Color(nsColor: .controlAccentColor)
    }

    var isCustom: Bool { Color(hexString: accent) != nil }

    func reload() {
        let text = (try? String(contentsOf: url, encoding: .utf8)) ?? ""
        let nextAccent = (Self.readValue("accent", in: text) ?? "system").lowercased()
        if nextAccent != accent { accent = nextAccent }

        let nextCoding = Self.readValue("colour_coding", in: text).flatMap { ColourCoding(rawValue: $0.lowercased()) } ?? .param
        if nextCoding != colourCoding { colourCoding = nextCoding }
    }

    func setAccent(_ value: String) {
        accent = value.lowercased()
        setPref(key: "accent", value: accent)
    }

    func setColourCoding(_ value: ColourCoding) {
        colourCoding = value
        setPref(key: "colour_coding", value: value.rawValue)
    }

    private func setPref(key: String, value: String) {
        var text = (try? String(contentsOf: url, encoding: .utf8)) ?? legacyTheme().map { "theme = \"\($0)\"\n" } ?? ""
        var lines = text.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
        let line = "\(key) = \"\(value)\""
        lines.removeAll { $0.trimmingCharacters(in: .whitespaces).isEmpty }
        if let i = lines.firstIndex(where: { Self.key(of: $0) == key }) {
            lines[i] = line
        } else {
            lines.append(line)
        }
        text = lines.joined(separator: "\n") + "\n"
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try? text.write(to: url, atomically: true, encoding: .utf8)
        try? FileManager.default.removeItem(at: dir.appendingPathComponent("ui.json"))
    }

    private func legacyTheme() -> String? {
        guard let data = try? Data(contentsOf: dir.appendingPathComponent("ui.json")),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return nil }
        return obj["theme"] as? String
    }

    private static func key(of line: String) -> String? {
        guard let eq = line.firstIndex(of: "=") else { return nil }
        return line[..<eq].trimmingCharacters(in: .whitespaces)
    }

    static func readValue(_ key: String, in text: String) -> String? {
        for line in text.split(separator: "\n").map(String.init) where Self.key(of: line) == key {
            let raw = line[line.index(after: line.firstIndex(of: "=")!)...].trimmingCharacters(in: .whitespaces)
            return raw.trimmingCharacters(in: CharacterSet(charactersIn: "\"'"))
        }
        return nil
    }
}

enum SoundMode: String, CaseIterable, Identifiable {
    case simple = "Simple"
    case graphic = "Graphic"
    case parametric = "Parametric"
    var id: String { rawValue }
}

enum Page: String, CaseIterable, Identifiable {
    case sound, effects, headphones, apps, settings
    var id: String { rawValue }

    var title: String {
        switch self {
        case .sound: return "Equalizer"
        case .effects: return "Effects"
        case .headphones: return "Headphones & Outputs"
        case .apps: return "App Volume"
        case .settings: return "Settings"
        }
    }

    var symbol: String {
        switch self {
        case .sound: return "slider.vertical.3"
        case .effects: return "dial.medium"
        case .headphones: return "headphones"
        case .apps: return "speaker.wave.2"
        case .settings: return "gearshape"
        }
    }

    var short: String {
        switch self {
        case .sound: return "EQ"
        case .effects: return "Effects"
        case .headphones: return "Headphones"
        case .apps: return "Apps"
        case .settings: return "Settings"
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

private final class ScrollWheelRouter: @unchecked Sendable {
    static let shared = ScrollWheelRouter()
    private static let pageScrollGrace: TimeInterval = 0.4

    private final class Weak {
        weak var holder: ScrollWheelHolder?
        init(_ h: ScrollWheelHolder) { holder = h }
    }

    private var holders: [Weak] = []
    private var monitor: Any?
    private var lastPassedAt: TimeInterval = 0
    private weak var claimed: ScrollWheelHolder?

    func add(_ h: ScrollWheelHolder) {
        holders.removeAll { $0.holder == nil || $0.holder === h }
        holders.append(Weak(h))
        guard monitor == nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { [weak self] event in
            self?.route(event) ?? event
        }
    }

    func remove(_ h: ScrollWheelHolder) {
        holders.removeAll { $0.holder == nil || $0.holder === h }
        if claimed === h { claimed = nil }
    }

    private func holder(at event: NSEvent) -> ScrollWheelHolder? {
        for w in holders.reversed() {
            guard let h = w.holder, let view = h.view, let win = view.window,
                  event.window === win, !view.isHiddenOrHasHiddenAncestor else { continue }
            let rect = view.bounds.intersection(view.visibleRect)
            if rect.contains(view.convert(event.locationInWindow, from: nil)) { return h }
        }
        return nil
    }

    private func route(_ event: NSEvent) -> NSEvent? {
        let ts = event.timestamp
        let pageScrolling = ts - lastPassedAt < Self.pageScrollGrace
        var target: ScrollWheelHolder?
        if !event.momentumPhase.isEmpty {
            target = nil
        } else if event.phase.isEmpty {
            target = pageScrolling ? nil : holder(at: event)
        } else {
            if event.phase.contains(.began) {
                claimed = pageScrolling ? nil : holder(at: event)
            }
            target = claimed
            if event.phase.contains(.ended) || event.phase.contains(.cancelled) {
                claimed = nil
            }
        }
        if let target {
            let dy = Double(event.scrollingDeltaY)
            if abs(dy) <= 0.001 { return nil }
            if target.onScroll(event.hasPreciseScrollingDeltas ? dy / 8 : dy) { return nil }
            if claimed === target { claimed = nil }
        }
        if abs(event.scrollingDeltaY) > 0.001 || abs(event.scrollingDeltaX) > 0.001 {
            lastPassedAt = ts
        }
        return event
    }
}

private final class ScrollWheelHolder: @unchecked Sendable {
    var onScroll: (Double) -> Bool = { _ in false }
    weak var view: NSView?

    func install() {
        ScrollWheelRouter.shared.add(self)
    }

    func remove() {
        ScrollWheelRouter.shared.remove(self)
    }
}

private final class ScrollWheelAnchorView: NSView {
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
}

private struct ScrollWheelAnchor: NSViewRepresentable {
    var holder: ScrollWheelHolder

    func makeNSView(context: Context) -> ScrollWheelAnchorView {
        let v = ScrollWheelAnchorView()
        holder.view = v
        return v
    }

    func updateNSView(_ nsView: ScrollWheelAnchorView, context: Context) {
        holder.view = nsView
    }
}

struct ScrollWheelModifier: ViewModifier {
    var onScroll: (Double) -> Bool
    @State private var holder = ScrollWheelHolder()

    init(onScroll: @escaping (Double) -> Void) {
        self.onScroll = { dy in
            onScroll(dy)
            return true
        }
    }

    init(onScrollHandled: @escaping (Double) -> Bool) {
        self.onScroll = onScrollHandled
    }

    func body(content: Content) -> some View {
        holder.onScroll = onScroll
        return content
            .background(ScrollWheelAnchor(holder: holder))
            .onAppear { holder.install() }
            .onDisappear { holder.remove() }
    }
}

extension View {
    func onScrollWheel(perform: @escaping (Double) -> Void) -> some View {
        modifier(ScrollWheelModifier(onScroll: perform))
    }

    func onScrollWheelIf(_ perform: @escaping (Double) -> Bool) -> some View {
        modifier(ScrollWheelModifier(onScrollHandled: perform))
    }
}

/// Two segmented output bars plus a clip light. Click clears the clip latch.
struct OutputMeter: View {
    @Bindable var store: EqxStore
    private static let segments = 14

    var body: some View {
        HStack(spacing: 6) {
            VStack(spacing: 2) {
                bar(store.peakOutL)
                bar(store.peakOutR)
            }
            .frame(width: 56)
            Rectangle()
                .fill(store.clipL || store.clipR ? Palette.clip : Palette.hairline)
                .frame(width: 6, height: 6)
        }
        .contentShape(Rectangle())
        .onTapGesture { store.clearClip() }
        .help(store.clipL || store.clipR ? "Output clipped. Lower the preamp or turn on Auto preamp. Click to reset." : "Output level")
        .accessibilityElement()
        .accessibilityLabel("Output level")
        .accessibilityValue(store.clipL || store.clipR ? "Clipping" : String(format: "%.0f dB", max(store.peakOutL, store.peakOutR)))
    }

    private func bar(_ db: Double) -> some View {
        let n = Self.segments
        let lit = Int((((db + 60) / 60).clamped(to: 0...1) * Double(n)).rounded())
        return HStack(spacing: 1) {
            ForEach(0..<n, id: \.self) { i in
                Rectangle().fill(i < lit ? segmentColor(i, of: n) : Palette.ink.opacity(0.1))
            }
        }
        .frame(height: 3)
    }

    private func segmentColor(_ i: Int, of n: Int) -> Color {
        if Double(i + 1) / Double(n) * 60 - 60 > -9 { return Palette.accent }
        return Palette.ink.opacity(0.85)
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

struct NoticeLine: View {
    var notice: StatusNotice
    var perform: ((StatusNotice.Action) -> Void)? = nil

    var body: some View {
        let problem = notice.kind == .problem
        VStack(alignment: .leading, spacing: 3) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                if problem { Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(Palette.error) }
                Text(notice.title).foregroundStyle(problem ? Palette.ink : Color.secondary)
            }
            .font(.callout)
            if let d = notice.detail {
                Text(d).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            if let perform, let a = notice.action, let t = notice.actionTitle {
                Button(t) { perform(a) }.controlSize(.small)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
    }
}

@MainActor
final class ColorPanelBridge: NSObject {
    static let shared = ColorPanelBridge()
    private var onChange: ((Color) -> Void)?

    func open(initial: Color, onChange: @escaping (Color) -> Void) {
        self.onChange = onChange
        let panel = NSColorPanel.shared
        panel.showsAlpha = false
        panel.isContinuous = true
        panel.color = NSColor(initial)
        panel.setTarget(self)
        panel.setAction(#selector(changed(_:)))
        panel.orderFront(nil)
    }

    @objc private func changed(_ sender: NSColorPanel) {
        onChange?(Color(nsColor: sender.color))
    }
}

extension View {
    func panelRow() -> some View {
        padding(.horizontal, 14).padding(.vertical, 10).frame(maxWidth: .infinity, alignment: .leading)
    }
}

struct WindowDragArea: NSViewRepresentable {
    final class DragView: NSView {
        override func mouseDown(with event: NSEvent) {
            if event.clickCount == 2 { window?.performZoom(nil) } else { window?.performDrag(with: event) }
        }
    }

    func makeNSView(context: Context) -> NSView { DragView() }
    func updateNSView(_ nsView: NSView, context: Context) {}
}

struct WindowFullScreenReader: NSViewRepresentable {
    @Binding var isFullScreen: Bool

    final class ObserverView: NSView {
        var onChange: (Bool) -> Void
        private var tokens: [NSObjectProtocol] = []
        private weak var observedWindow: NSWindow?

        init(onChange: @escaping (Bool) -> Void) {
            self.onChange = onChange
            super.init(frame: .zero)
        }

        required init?(coder: NSCoder) { fatalError() }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard observedWindow !== window else { return }
            tokens.forEach(NotificationCenter.default.removeObserver)
            tokens.removeAll()
            observedWindow = window
            guard let w = window else { return }
            onChange(w.styleMask.contains(.fullScreen))
            let nc = NotificationCenter.default
            tokens.append(nc.addObserver(forName: NSWindow.willEnterFullScreenNotification, object: w, queue: .main) { [weak self] _ in
                self?.onChange(true)
            })
            tokens.append(nc.addObserver(forName: NSWindow.didEnterFullScreenNotification, object: w, queue: .main) { [weak self, weak w] _ in
                self?.onChange(w?.styleMask.contains(.fullScreen) ?? true)
            })
            tokens.append(nc.addObserver(forName: NSWindow.willExitFullScreenNotification, object: w, queue: .main) { [weak self] _ in
                self?.onChange(false)
            })
            tokens.append(nc.addObserver(forName: NSWindow.didExitFullScreenNotification, object: w, queue: .main) { [weak self, weak w] _ in
                self?.onChange(w?.styleMask.contains(.fullScreen) ?? false)
            })
        }

        deinit {
            tokens.forEach(NotificationCenter.default.removeObserver)
        }
    }

    func makeNSView(context: Context) -> ObserverView {
        ObserverView { val in
            DispatchQueue.main.async {
                if isFullScreen != val { isFullScreen = val }
            }
        }
    }

    func updateNSView(_ nsView: ObserverView, context: Context) {
        nsView.onChange = { val in
            DispatchQueue.main.async {
                if isFullScreen != val { isFullScreen = val }
            }
        }
    }
}
