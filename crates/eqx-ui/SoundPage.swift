import SwiftUI

struct SoundPage: View {
    @Bindable var store: EqxStore
    @AppStorage("soundMode") private var modeRaw = SoundMode.simple.rawValue
    @AppStorage("dbRange") private var dbRange = 12.0

    private var mode: SoundMode { SoundMode(rawValue: modeRaw) ?? .simple }

    var body: some View {
        VStack(spacing: 0) {
            PageTopBar {
                ModeStrip(items: SoundMode.allCases.map { ($0.rawValue, $0.rawValue) }, selection: $modeRaw)
            } trailing: {
                HoldToBypassButton(store: store)
                CompareControls(store: store)
                PresetMenu(store: store)
                    .menuStyle(.borderlessButton)
                    .fixedSize()
                Menu {
                    if mode != .simple {
                        Picker("Graph Range", selection: $dbRange) {
                            Text("±6 dB").tag(6.0)
                            Text("±12 dB").tag(12.0)
                            Text("±24 dB").tag(24.0)
                        }
                        Divider()
                    }
                    Button("Reset to Flat") { store.resetToFlat() }
                } label: {
                    Image(systemName: "ellipsis")
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .fixedSize()
                .help("More: graph range, reset to flat (keeps your headphone correction)")
            }
            switch mode {
            case .simple: SimpleSound(store: store)
            case .graphic: GraphicSound(store: store, dbRange: dbRange)
            case .parametric: ParametricSound(store: store, dbRange: dbRange)
            }
        }
    }
}

// MARK: Simple

struct SimpleSound: View {
    @Bindable var store: EqxStore
    @AppStorage("browsePresets") private var browsing = false
    @AppStorage(PinnedPresets.key) private var pinnedRaw: String?

    private var yours: [String] {
        var out: [String] = []
        for p in [store.activePreset] + store.userPresets + PinnedPresets.decode(pinnedRaw) where store.presets.contains(p) && !out.contains(p) {
            out.append(p)
        }
        return out
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 28) {
                EqGraph(store: store, interactive: false, dbRange: 12, showSpectrum: true, showLabels: true)
                    .frame(height: 190)
                    .clipShape(RoundedRectangle(cornerRadius: 4))
                    .panel()

                if let s = store.suggestion {
                    SuggestionBanner(store: store, suggestion: s)
                }

                VStack(alignment: .leading, spacing: 12) {
                    SectionHeader(title: "Presets") {
                        Button(browsing ? "Hide built-in" : "Browse all") { browsing.toggle() }
                            .buttonStyle(.borderless)
                            .font(.callout)
                    }
                    if yours.isEmpty && !browsing {
                        Text("Custom sound, not saved as a preset. Save it with ⌘S or browse the built-in presets.")
                            .font(.callout).foregroundStyle(.secondary)
                    }
                    PresetTiles(store: store, names: yours)
                    if browsing {
                        PresetTiles(store: store, names: BuiltinPresets.all.filter { store.presets.contains($0) && !yours.contains($0) })
                    }
                }

                VStack(alignment: .leading, spacing: 12) {
                    SectionHeader("Tone")
                    VStack(spacing: 12) {
                        ToneSlider(store: store, label: "Bass", range: 20...180, freq: 100, kind: .LowShelf)
                        ToneSlider(store: store, label: "Mids", range: 181...3000, freq: 1000, kind: .Peak)
                        ToneSlider(store: store, label: "Treble", range: 3001...20000, freq: 8000, kind: .HighShelf)
                    }
                    .frame(maxWidth: 560)
                }

                VStack(alignment: .leading, spacing: 12) {
                    SectionHeader(title: "Effects") {
                        AddEffectMenu(store: store).menuStyle(.borderlessButton).fixedSize()
                    }
                    if store.settings.effects.isEmpty {
                        Text("None. Effects shape the sound after the EQ.").font(.callout).foregroundStyle(.secondary)
                    }
                    ForEach(Array(store.settings.effects.enumerated()), id: \.offset) { i, fx in
                        SwitchRow(isOn: Binding(get: { i < store.settings.effects.count && store.settings.effects[i].isEnabled }, set: { store.setEffectEnabled(at: i, on: $0) })) {
                            Label(fx.title, systemImage: fx.kind.symbol)
                        }
                        .help(fx.kind.blurb)
                        .frame(maxWidth: 560)
                    }
                }
            }
            .padding(24)
        }
    }
}

struct PresetTiles: View {
    @Bindable var store: EqxStore
    var names: [String]

    var body: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 150), spacing: 8)], alignment: .leading, spacing: 8) {
            ForEach(names, id: \.self) { name in
                let active = store.activePreset == name
                Button {
                    store.loadPreset(name)
                } label: {
                    VStack(alignment: .leading, spacing: 3) {
                        Text(name)
                            .font(.system(size: 13, weight: .medium))
                            .foregroundStyle(active ? Palette.accent : Palette.ink)
                            .lineLimit(1)
                        Text(BuiltinPresets.describe(name) ?? "Your preset")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 10)
                    .panel(selected: active)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(active ? .isSelected : [])
            }
        }
    }
}

struct ToneSlider: View {
    @Bindable var store: EqxStore
    var label: String
    var range: ClosedRange<Double>
    var freq: Double
    var kind: FilterType
    @State private var editing = false

    private var value: Double {
        let m = store.settings.bands.filter { $0.enabled && range.contains($0.freq) && $0.kind.hasGain }
        guard !m.isEmpty else { return 0 }
        return m.reduce(0) { $0 + $1.gain_db } / Double(m.count)
    }

    var body: some View {
        HStack(spacing: 12) {
            Text(label).frame(width: 56, alignment: .leading)
            Slider(value: Binding(get: { value }, set: { set($0) }), in: -12...12, onEditingChanged: { e in
                if e { store.beginUndoGroup() }
                editing = e
            })
            Text(formatDb(value)).font(.pixel(11)).foregroundStyle(value == 0 ? .secondary : Palette.ink).frame(width: 70, alignment: .trailing)
        }
        .accessibilityElement(children: .combine)
    }

    private func set(_ target: Double) {
        let delta = (target - value)
        store.mutate({ s in
            var matched = false
            for i in s.bands.indices where s.bands[i].enabled && range.contains(s.bands[i].freq) && s.bands[i].kind.hasGain {
                s.bands[i].gain_db = ((s.bands[i].gain_db + delta) * 2).rounded() / 2
                matched = true
            }
            if !matched, s.bands.count < 64 {
                s.bands.append(BandParams(kind: kind, freq: freq, gain_db: (target * 2).rounded() / 2, q: 0.71))
            }
        }, recordUndo: false)
    }
}

struct SuggestionBanner: View {
    @Bindable var store: EqxStore
    var suggestion: AutoEqSuggestion

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: "headphones").font(.title2).foregroundStyle(Palette.accent)
            VStack(alignment: .leading, spacing: 2) {
                Text("Correct for \(suggestion.hit.name)?").font(.body.weight(.semibold))
                Text("Optional. Evens out the tuning of your headphones based on a lab measurement (by \(suggestion.hit.source)). Your sound settings stay as they are, and you can turn it off any time.")
                    .font(.caption).foregroundStyle(.secondary)
            }
            Spacer()
            Button("Not Now") { store.dismissSuggestion() }
            Button("Apply") { store.applyAutoEq(suggestion.hit) }
                .buttonStyle(.borderedProminent)
                .disabled(store.autoEqApplying != nil)
        }
        .padding(14)
        .panel(selected: true)
    }
}

// MARK: Graphic

struct GraphicSound: View {
    @Bindable var store: EqxStore
    var dbRange: Double
    static let freqs: [Double] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000]

    private var isGraphic: Bool {
        let b = store.settings.bands
        return b.count == 10 && zip(b, Self.freqs).allSatisfy { abs($0.freq - $1) < 1 && $0.kind == .Peak }
    }

    var body: some View {
        VStack(spacing: 16) {
            EqGraph(store: store, interactive: false, dbRange: dbRange)
                .frame(minHeight: 180)
                .clipShape(RoundedRectangle(cornerRadius: 4))
                .panel()
            if isGraphic {
                HStack(spacing: 0) {
                    ForEach(0..<10, id: \.self) { i in
                        Fader(store: store, index: i, range: dbRange)
                            .frame(maxWidth: .infinity)
                    }
                }
                .frame(height: 230)
            } else {
                VStack(spacing: 10) {
                    Text("This sound uses \(store.settings.bands.count) custom bands.")
                        .font(.headline)
                    Text("The graphic editor works with 10 fixed bands. Converting keeps the curve as close as possible, but fine details may be lost.")
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                        .frame(maxWidth: 420)
                    Button("Convert to 10 Bands") { convert() }
                }
                .frame(maxWidth: .infinity, minHeight: 230)
            }
        }
        .padding(.horizontal, 24)
        .padding(.bottom, 24)
    }

    private func convert() {
        let sr = store.status?.sample_rate ?? 48000
        store.mutate { s in
            let gains = Self.freqs.map { f in s.bands.reduce(0.0) { $0 + BiquadEval.magnitudeDb(band: $1, freq: f, sampleRate: sr) } }
            s.bands = zip(Self.freqs, gains).map { BandParams(kind: .Peak, freq: $0, gain_db: (($1 * 2).rounded() / 2).clamped(to: -12...12), q: 1.41) }
            s.solo_band = nil
        }
    }
}

struct Fader: View {
    @Bindable var store: EqxStore
    var index: Int
    var range: Double
    @State private var start: Double? = nil

    private var gain: Double { index < store.settings.bands.count ? store.settings.bands[index].gain_db : 0 }

    var body: some View {
        VStack(spacing: 6) {
            Text(String(format: "%+.1f", gain)).font(.pixel(11)).foregroundStyle(gain == 0 ? .secondary : Palette.ink)
            GeometryReader { geo in
                let h = geo.size.height
                let frac = CGFloat((gain / range).clamped(to: -1...1))
                let thumbY = h / 2 - frac * (h / 2 - 8)
                ZStack {
                    Rectangle().fill(Palette.hairline).frame(width: 2)
                    Rectangle().fill(Palette.ink.opacity(0.3)).frame(width: 12, height: 1).position(x: geo.size.width / 2, y: h / 2)
                    Rectangle()
                        .fill(Palette.accent)
                        .frame(width: 2, height: abs(thumbY - h / 2))
                        .position(x: geo.size.width / 2, y: (thumbY + h / 2) / 2)
                    RoundedRectangle(cornerRadius: 2)
                        .fill(Palette.raised)
                        .overlay(RoundedRectangle(cornerRadius: 2).strokeBorder(gain == 0 ? Palette.ink.opacity(0.4) : Palette.accent))
                        .overlay(Rectangle().fill(Palette.ink.opacity(0.7)).frame(width: 14, height: 1))
                        .frame(width: 28, height: 14)
                        .position(x: geo.size.width / 2, y: thumbY)
                }
                .contentShape(Rectangle())
                .gesture(DragGesture(minimumDistance: 0).onChanged { v in
                    if start == nil {
                        store.beginUndoGroup()
                        start = gain
                    }
                    let fine = NSEvent.modifierFlags.contains(.option) ? 0.2 : 1.0
                    let delta = -Double(v.translation.height / (h / 2 - 8)) * range * fine
                    set(((start ?? 0) + delta) * 2)
                }.onEnded { _ in start = nil })
                .onTapGesture(count: 2) { store.beginUndoGroup(); set(0) }
            }
            Text(formatHzShort(GraphicSound.freqs[index])).font(.pixel(11)).foregroundStyle(.secondary)
        }
        .accessibilityElement()
        .accessibilityLabel("\(formatHz(GraphicSound.freqs[index]))")
        .accessibilityValue(formatDb(gain))
        .accessibilityAdjustableAction { dir in
            store.beginUndoGroup()
            set((gain + (dir == .increment ? 0.5 : -0.5)) * 2)
        }
    }

    /// `doubled` is twice the target gain so values snap to 0.5 dB.
    private func set(_ doubled: Double) {
        let g = (doubled.rounded() / 2).clamped(to: -range...range)
        store.mutate({ s in if index < s.bands.count { s.bands[index].gain_db = g } }, recordUndo: false)
    }
}

// MARK: Parametric

struct ParametricSound: View {
    @Bindable var store: EqxStore
    var dbRange: Double

    var body: some View {
        VStack(spacing: 12) {
            EqGraph(store: store, interactive: true, dbRange: dbRange)
                .frame(minHeight: 260)
                .clipShape(RoundedRectangle(cornerRadius: 4))
                .panel()
            BandStrip(store: store)
            if let i = store.selectedBandIndex, i < store.settings.bands.count {
                BandInspector(store: store, index: i)
            } else {
                Text("Double-click the graph to add a band. Select a band to edit it.")
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, minHeight: 56)
            }
            OutputStageRow(store: store)
        }
        .padding(.horizontal, 24)
        .padding(.bottom, 24)
        .onDeleteCommand {
            guard let i = store.selectedBandIndex, i < store.settings.bands.count else { return }
            store.mutate { s in
                s.bands.remove(at: i)
                s.solo_band = nil
            }
            store.selectedBandIndex = store.settings.bands.isEmpty ? nil : min(i, store.settings.bands.count - 1)
        }
    }
}

struct BandStrip: View {
    @Bindable var store: EqxStore

    var body: some View {
        HStack(spacing: 6) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(Array(store.settings.bands.enumerated()), id: \.offset) { i, b in
                        let sel = store.selectedBandIndex == i
                        Button {
                            store.selectedBandIndex = i
                        } label: {
                            HStack(spacing: 4) {
                                Text("\(i + 1)").foregroundStyle(sel ? Palette.accent : Palette.ink)
                                Text(formatHzShort(b.freq))
                                if b.kind.hasGain { Text(String(format: "%+.1f", b.gain_db)).foregroundStyle(.secondary) }
                            }
                            .font(.pixel(11))
                            .opacity(b.enabled ? 1 : 0.45)
                            .padding(.horizontal, 9)
                            .padding(.vertical, 6)
                            .panel(selected: sel)
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            Button {
                store.mutate { s in if s.bands.count < 64 { s.bands.append(BandParams(kind: .Peak, freq: 1000, gain_db: 0, q: 1)) } }
                store.selectedBandIndex = store.settings.bands.count - 1
            } label: { Label("Add Band", systemImage: "plus") }
            .disabled(store.settings.bands.count >= 64)
        }
    }
}

struct BandInspector: View {
    @Bindable var store: EqxStore
    var index: Int

    private var band: BandParams { store.settings.bands[index] }

    private func update(_ f: @escaping (inout BandParams) -> Void) {
        store.mutate { s in if index < s.bands.count { f(&s.bands[index]) } }
    }

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 16) {
            Toggle("Band \(index + 1)", isOn: Binding(get: { band.enabled }, set: { v in update { $0.enabled = v } }))
                .toggleStyle(.checkbox)
                .fontWeight(.semibold)
            Picker("Type", selection: Binding(get: { band.kind }, set: { k in update { $0.kind = k } })) {
                ForEach(FilterType.common, id: \.self) { Text($0.label).tag($0) }
                Divider()
                ForEach(FilterType.advanced, id: \.self) { Text($0.label).tag($0) }
            }
            .fixedSize()
            LabeledContent("Frequency") {
                NumberField(value: band.freq, format: { formatHz($0) }, parse: parseNumber, width: 86) { v in update { $0.freq = v.clamped(to: 20...20000) } }
            }
            LabeledContent("Gain") {
                NumberField(value: band.gain_db, format: { formatDb($0) }, parse: parseNumber, width: 76) { v in update { $0.gain_db = v.clamped(to: -24...24) } }
            }
            .disabled(!band.kind.hasGain)
            LabeledContent("Q") {
                NumberField(value: band.q, format: { String(format: "%.2f", $0) }, parse: parseNumber, width: 56) { v in update { $0.q = v.clamped(to: 0.1...20) } }
            }
            Spacer(minLength: 0)
            Menu {
                Picker("Channels", selection: Binding(get: { band.channel }, set: { c in update { $0.channel = c } })) {
                    ForEach(ChannelMode.allCases, id: \.self) { Text($0.label).tag($0) }
                }
                Button(store.settings.solo_band == index ? "Stop Solo" : "Solo This Band") {
                    store.mutate({ $0.solo_band = $0.solo_band == index ? nil : index }, recordUndo: false)
                }
                Divider()
                Button("Delete Band", role: .destructive) {
                    store.mutate { s in
                        if index < s.bands.count { s.bands.remove(at: index) }
                        s.solo_band = nil
                    }
                    store.selectedBandIndex = store.settings.bands.isEmpty ? nil : min(index, store.settings.bands.count - 1)
                }
            } label: { Image(systemName: "ellipsis.circle") }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .help("More band options")
        }
        .padding(12)
        .panel()
        .overlay(alignment: .topTrailing) {
            if store.settings.solo_band == index {
                Text("SOLO").font(.pixel(11)).foregroundStyle(Palette.warning).padding(4)
            }
        }
    }
}

struct OutputStageRow: View {
    @Bindable var store: EqxStore

    var body: some View {
        let eff = BiquadEval.effectivePreampDb(store.settings, sampleRate: store.status?.sample_rate ?? 48000)
        HStack(spacing: 20) {
            Toggle("Auto preamp", isOn: Binding(get: { store.settings.auto_preamp }, set: { v in store.mutate { $0.auto_preamp = v } }))
                .toggleStyle(.checkbox)
                .fixedSize()
                .help("Lowers the level just enough that EQ boosts can't clip")
            HStack(spacing: 8) {
                Text("Preamp").fixedSize()
                Slider(value: Binding(get: { store.settings.auto_preamp ? eff : store.settings.preamp_db }, set: { v in store.mutate({ $0.preamp_db = (v * 10).rounded() / 10 }, recordUndo: false) }), in: -24...24, onEditingChanged: { if $0 { store.beginUndoGroup() } })
                    .frame(minWidth: 100, maxWidth: 180)
                    .disabled(store.settings.auto_preamp)
                Text(formatDb(store.settings.auto_preamp ? eff : store.settings.preamp_db)).font(.pixel(11)).foregroundStyle(.secondary).frame(width: 70, alignment: .trailing)
            }
            HStack(spacing: 8) {
                Text("Balance").fixedSize()
                Slider(value: Binding(get: { store.settings.balance }, set: { v in store.mutate({ $0.balance = abs(v) < 0.03 ? 0 : v }, recordUndo: false) }), in: -1...1, onEditingChanged: { if $0 { store.beginUndoGroup() } })
                    .frame(minWidth: 80, maxWidth: 140)
                Text(balanceText).font(.pixel(11)).foregroundStyle(.secondary).frame(width: 44, alignment: .trailing)
            }
            Spacer()
        }
        .font(.callout)
    }

    private var balanceText: String {
        let b = store.settings.balance
        if abs(b) < 0.01 { return "C" }
        return b < 0 ? "L\(Int(-b * 100))" : "R\(Int(b * 100))"
    }
}
