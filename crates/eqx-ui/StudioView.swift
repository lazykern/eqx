import AppKit
import SwiftUI

enum StudioSection: String, CaseIterable, Identifiable {
    case eq = "EQ"
    case effects = "Effects"
    case apps = "Apps"
    case profiles = "Profiles"

    var id: String { rawValue }

    var icon: String {
        switch self {
        case .eq: return "waveform.path.ecg"
        case .effects: return "sparkles"
        case .apps: return "square.stack.3d.up.fill"
        case .profiles: return "headphones"
        }
    }
}

struct StudioView: View {
    @Bindable var store: EqxStore
    @State private var section: StudioSection = .eq
    @State private var eqMode: EqMode = .parametric
    @State private var dbRange: Double = 18.0
    @State private var savePrompt = false
    @State private var presetName = ""
    @State private var addEffectSheet = false
    @State private var addEffectFilter = ""
    @State private var autoEqQuery = ""

    var body: some View {
        HStack(spacing: 0) {
            leftRail
                .frame(width: 152)
                .background(StudioTheme.railBg)

            Rectangle().fill(StudioTheme.border).frame(width: 1)

            VStack(spacing: 0) {
                topBar
                if !store.message.isEmpty {
                    bannerBar
                }
                Rectangle().fill(StudioTheme.border).frame(height: 1)
                sectionBody
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .padding(14)
            }
            .background(StudioTheme.bg)

            Rectangle().fill(StudioTheme.border).frame(width: 1)

            rightMasterStrip
                .frame(width: 196)
                .background(StudioTheme.railBg)
        }
        .frame(minWidth: 960, minHeight: 640)
        .background(StudioTheme.bg)
        .preferredColorScheme(.dark)
        .sheet(isPresented: $savePrompt) { savePresetSheet }
        .sheet(isPresented: $addEffectSheet) {
            AddEffectSheet(store: store, filter: $addEffectFilter, isPresented: $addEffectSheet)
        }
    }

    private var leftRail: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 8) {
                Circle()
                    .fill(store.status != nil ? StudioTheme.emerald : StudioTheme.coral)
                    .frame(width: 8, height: 8)
                    .shadow(color: (store.status != nil ? StudioTheme.emerald : StudioTheme.coral).opacity(0.6), radius: 4)
                Text("eqx")
                    .font(.system(size: 17, weight: .bold, design: .rounded))
                    .foregroundStyle(StudioTheme.textPrimary)
                Text("STUDIO")
                    .font(.system(size: 9, weight: .bold))
                    .tracking(1.1)
                    .foregroundStyle(StudioTheme.cyan)
                    .padding(.horizontal, 5)
                    .padding(.vertical, 2)
                    .background(StudioTheme.cyan.opacity(0.14), in: RoundedRectangle(cornerRadius: 4))
            }
            .padding(.top, 34)
            .padding(.horizontal, 14)

            VStack(spacing: 5) {
                ForEach(StudioSection.allCases) { sec in
                    let active = section == sec
                    Button {
                        section = sec
                    } label: {
                        HStack(spacing: 9) {
                            Image(systemName: sec.icon)
                                .font(.system(size: 13, weight: .semibold))
                                .frame(width: 18)
                            Text(sec.rawValue)
                                .font(.system(size: 13, weight: active ? .semibold : .medium))
                            Spacer()
                            if sec == .effects && !store.settings.effects.isEmpty {
                                Text("\(store.settings.effects.filter(\.isEnabled).count)")
                                    .font(.system(size: 10, weight: .bold, design: .monospaced))
                                    .foregroundStyle(active ? StudioTheme.cyan : StudioTheme.textMuted)
                            }
                        }
                        .foregroundStyle(active ? StudioTheme.textPrimary : StudioTheme.textSecondary)
                        .padding(.horizontal, 11)
                        .padding(.vertical, 9)
                        .background(
                            RoundedRectangle(cornerRadius: 9, style: .continuous)
                                .fill(active ? StudioTheme.elevated : Color.clear)
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: 9, style: .continuous)
                                .stroke(active ? StudioTheme.borderStrong : Color.clear, lineWidth: 1)
                        )
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 10)

            Spacer()

            VStack(alignment: .leading, spacing: 4) {
                if let st = store.status {
                    Text(String(format: "%.0f Hz", st.sample_rate))
                        .font(.system(size: 11, weight: .semibold, design: .monospaced))
                        .foregroundStyle(StudioTheme.textPrimary)
                    Text("\(st.callbacks) callbacks")
                        .font(.system(size: 10, design: .monospaced))
                        .foregroundStyle(StudioTheme.textMuted)
                } else {
                    Text("Daemon offline")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(StudioTheme.coral)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .studioCard(cornerRadius: 9, padding: 10)
            .padding(.horizontal, 10)
            .padding(.bottom, 12)
        }
    }

    private var topBar: some View {
        HStack(spacing: 10) {
            Button {
                store.mutate { $0.bypass.toggle() }
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: "power")
                        .font(.system(size: 11, weight: .bold))
                    Text(store.settings.bypass ? "Bypassed" : "Active")
                        .font(.system(size: 12, weight: .semibold))
                }
                .foregroundStyle(store.settings.bypass ? StudioTheme.textSecondary : StudioTheme.emerald)
                .padding(.horizontal, 11)
                .padding(.vertical, 6)
                .background(
                    Capsule().fill(store.settings.bypass ? StudioTheme.surface : StudioTheme.emerald.opacity(0.14))
                )
                .overlay(
                    Capsule().stroke(store.settings.bypass ? StudioTheme.border : StudioTheme.emerald.opacity(0.45), lineWidth: 1)
                )
            }
            .buttonStyle(.plain)

            Menu {
                Toggle("Keep Effects when loading EQ", isOn: $store.keepEffectsOnPresetLoad)
                Divider()
                ForEach(store.presets, id: \.self) { p in
                    Button(p) { store.loadPreset(p) }
                }
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: "slider.horizontal.3").foregroundStyle(StudioTheme.cyan)
                    Text(store.status?.active_preset.isEmpty == false ? (store.status?.active_preset ?? "Preset") : "Presets")
                        .lineLimit(1)
                }
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(StudioTheme.textPrimary)
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(StudioTheme.surface, in: RoundedRectangle(cornerRadius: 8))
                .overlay(RoundedRectangle(cornerRadius: 8).stroke(StudioTheme.border, lineWidth: 1))
            }
            .menuStyle(.borderlessButton)
            .fixedSize()

            Button {
                presetName = ""
                savePrompt = true
            } label: {
                Text("Save…")
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(StudioTheme.textPrimary)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    .background(StudioTheme.surface, in: RoundedRectangle(cornerRadius: 8))
                    .overlay(RoundedRectangle(cornerRadius: 8).stroke(StudioTheme.border, lineWidth: 1))
            }
            .buttonStyle(.plain)

            HStack(spacing: 4) {
                Button {
                    store.toggleAB()
                } label: {
                    Text(store.abIsB ? "B" : "A")
                        .font(.system(size: 11.5, weight: .bold, design: .monospaced))
                        .foregroundStyle(store.abIsB ? StudioTheme.amber : StudioTheme.cyan)
                        .padding(.horizontal, 9)
                        .padding(.vertical, 6)
                        .background(StudioTheme.surface, in: RoundedRectangle(cornerRadius: 8))
                        .overlay(RoundedRectangle(cornerRadius: 8).stroke(StudioTheme.border, lineWidth: 1))
                }
                .buttonStyle(.plain)
                .help("Toggle A/B Comparison")

                Button {
                    store.copyToOtherABSlot()
                } label: {
                    Image(systemName: "doc.on.doc")
                        .font(.system(size: 11))
                        .foregroundStyle(StudioTheme.textSecondary)
                        .padding(6)
                        .background(StudioTheme.surface, in: RoundedRectangle(cornerRadius: 8))
                        .overlay(RoundedRectangle(cornerRadius: 8).stroke(StudioTheme.border, lineWidth: 1))
                }
                .buttonStyle(.plain)
                .help("Copy current to other A/B slot")
            }

            HStack(spacing: 4) {
                Button { store.undo() } label: {
                    Image(systemName: "arrow.uturn.backward")
                        .font(.system(size: 11))
                        .foregroundStyle(store.undoStack.isEmpty ? StudioTheme.textMuted : StudioTheme.textPrimary)
                        .padding(6)
                        .background(StudioTheme.surface, in: RoundedRectangle(cornerRadius: 8))
                        .overlay(RoundedRectangle(cornerRadius: 8).stroke(StudioTheme.border, lineWidth: 1))
                }
                .buttonStyle(.plain)
                .disabled(store.undoStack.isEmpty)

                Button { store.redo() } label: {
                    Image(systemName: "arrow.uturn.forward")
                        .font(.system(size: 11))
                        .foregroundStyle(store.redoStack.isEmpty ? StudioTheme.textMuted : StudioTheme.textPrimary)
                        .padding(6)
                        .background(StudioTheme.surface, in: RoundedRectangle(cornerRadius: 8))
                        .overlay(RoundedRectangle(cornerRadius: 8).stroke(StudioTheme.border, lineWidth: 1))
                }
                .buttonStyle(.plain)
                .disabled(store.redoStack.isEmpty)
            }

            Spacer()

            Menu {
                ForEach(store.outputs) { o in
                    Button {
                        store.setOutput(o.uid)
                    } label: {
                        HStack {
                            Text(o.name)
                            if o.is_default { Image(systemName: "checkmark") }
                        }
                    }
                }
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: "hifispeaker.fill").foregroundStyle(StudioTheme.cyan)
                    Text(store.status?.output_name.isEmpty == false ? (store.status?.output_name ?? "Output") : "No Output")
                        .lineLimit(1)
                }
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(StudioTheme.textPrimary)
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(StudioTheme.surface, in: RoundedRectangle(cornerRadius: 8))
                .overlay(RoundedRectangle(cornerRadius: 8).stroke(StudioTheme.border, lineWidth: 1))
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .background(StudioTheme.bg)
    }

    private var bannerBar: some View {
        HStack(spacing: 8) {
            Image(systemName: "info.circle.fill").foregroundStyle(StudioTheme.amber)
            Text(store.message).font(.system(size: 11.5)).foregroundStyle(StudioTheme.textPrimary)
            Spacer()
            Button("Dismiss") { store.message = "" }
                .buttonStyle(.plain)
                .font(.system(size: 11, weight: .semibold))
                .foregroundStyle(StudioTheme.amber)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 6)
        .background(StudioTheme.amber.opacity(0.12))
    }

    @ViewBuilder
    private var sectionBody: some View {
        switch section {
        case .eq: eqSection
        case .effects: effectsSection
        case .apps: appsSection
        case .profiles: profilesSection
        }
    }

    // MARK: - 1. EQ Section

    private var eqSection: some View {
        VStack(spacing: 10) {
            eqToolbar

            EqCanvasView(store: store, dbRange: dbRange, showSpectrum: store.visualizerStyle != .off, interactive: true)
                .frame(minHeight: 260, maxHeight: store.showBandsDrawer && eqMode == .parametric ? 310 : .infinity)

            switch eqMode {
            case .easy: easyModeDeck
            case .graphic: graphicModeDeck
            case .parametric: parametricModeDeck
            }
        }
    }

    private var eqToolbar: some View {
        HStack(spacing: 8) {
            HStack(spacing: 2) {
                ForEach(EqMode.allCases) { mode in
                    let active = eqMode == mode
                    Button {
                        eqMode = mode
                    } label: {
                        Text(mode.rawValue)
                            .font(.system(size: 11.5, weight: active ? .semibold : .medium))
                            .foregroundStyle(active ? StudioTheme.textPrimary : StudioTheme.textSecondary)
                            .padding(.horizontal, 10)
                            .padding(.vertical, 5)
                            .background(active ? StudioTheme.elevated : Color.clear, in: RoundedRectangle(cornerRadius: 6))
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(3)
            .background(StudioTheme.surface, in: RoundedRectangle(cornerRadius: 8))
            .overlay(RoundedRectangle(cornerRadius: 8).stroke(StudioTheme.border, lineWidth: 1))

            HStack(spacing: 2) {
                ForEach(VisualizerStyle.allCases) { st in
                    let active = store.visualizerStyle == st
                    Button {
                        store.visualizerStyle = st
                    } label: {
                        Text(st.rawValue)
                            .font(.system(size: 11, weight: active ? .semibold : .medium))
                            .foregroundStyle(active ? StudioTheme.cyan : StudioTheme.textSecondary)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 5)
                            .background(active ? StudioTheme.cyan.opacity(0.14) : Color.clear, in: RoundedRectangle(cornerRadius: 6))
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(3)
            .background(StudioTheme.surface, in: RoundedRectangle(cornerRadius: 8))
            .overlay(RoundedRectangle(cornerRadius: 8).stroke(StudioTheme.border, lineWidth: 1))

            Button {
                store.visualizerAgc.toggle()
            } label: {
                Text("AGC")
                    .font(.system(size: 10.5, weight: .bold, design: .monospaced))
                    .foregroundStyle(store.visualizerAgc ? StudioTheme.emerald : StudioTheme.textMuted)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 5)
                    .background(store.visualizerAgc ? StudioTheme.emerald.opacity(0.14) : StudioTheme.surface, in: RoundedRectangle(cornerRadius: 7))
                    .overlay(RoundedRectangle(cornerRadius: 7).stroke(StudioTheme.border, lineWidth: 1))
            }
            .buttonStyle(.plain)
            .help("Auto-Gain Control for spectrum visualizer")

            Spacer()

            Menu("±\(Int(dbRange)) dB") {
                ForEach([6.0, 12.0, 18.0, 24.0], id: \.self) { r in
                    Button("±\(Int(r)) dB") { dbRange = r }
                }
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .font(.system(size: 11.5, weight: .medium, design: .monospaced))
            .padding(.horizontal, 8)
            .padding(.vertical, 5)
            .background(StudioTheme.surface, in: RoundedRectangle(cornerRadius: 7))
            .overlay(RoundedRectangle(cornerRadius: 7).stroke(StudioTheme.border, lineWidth: 1))

            Button {
                store.resetToFlat()
            } label: {
                Text("Reset Flat")
                    .font(.system(size: 11.5, weight: .medium))
                    .foregroundStyle(StudioTheme.textSecondary)
                    .padding(.horizontal, 9)
                    .padding(.vertical, 5)
                    .background(StudioTheme.surface, in: RoundedRectangle(cornerRadius: 7))
                    .overlay(RoundedRectangle(cornerRadius: 7).stroke(StudioTheme.border, lineWidth: 1))
            }
            .buttonStyle(.plain)
        }
    }

    // MARK: Easy Mode

    private func macroGain(minFreq: Double, maxFreq: Double) -> Double {
        let matching = store.settings.bands.filter { $0.enabled && $0.freq >= minFreq && $0.freq <= maxFreq }
        guard !matching.isEmpty else { return 0.0 }
        return matching.reduce(0.0) { $0 + $1.gain_db } / Double(matching.count)
    }

    private func setMacroGain(minFreq: Double, maxFreq: Double, defaultFreq: Double, defaultKind: FilterType, target: Double) {
        let current = macroGain(minFreq: minFreq, maxFreq: maxFreq)
        let delta = target - current
        store.mutate({ s in
            var matched = false
            for i in s.bands.indices where s.bands[i].enabled && s.bands[i].freq >= minFreq && s.bands[i].freq <= maxFreq {
                s.bands[i].gain_db = ((s.bands[i].gain_db + delta) * 2).rounded() / 2
                s.bands[i].gain_db = s.bands[i].gain_db.clamped(to: -18.0...18.0)
                matched = true
            }
            if !matched && s.bands.count < 64 {
                s.bands.append(BandParams(kind: defaultKind, freq: defaultFreq, gain_db: (target * 2).rounded() / 2, q: 0.71))
            }
        }, recordUndo: false)
    }

    private func applyMood(_ name: String) {
        if let match = store.presets.first(where: { $0.localizedCaseInsensitiveContains(name) }) {
            store.loadPreset(match, scope: "eq_only")
            return
        }
        store.mutate { s in
            switch name {
            case "Vocal":
                s.bands = [
                    BandParams(kind: .HighPass, freq: 80, gain_db: 0, q: 0.71),
                    BandParams(kind: .Peak, freq: 300, gain_db: -2.0, q: 1.2),
                    BandParams(kind: .Peak, freq: 2800, gain_db: 3.5, q: 1.1),
                    BandParams(kind: .HighShelf, freq: 9000, gain_db: 2.0, q: 0.71),
                ]
            case "Warm":
                s.bands = [
                    BandParams(kind: .LowShelf, freq: 140, gain_db: 3.5, q: 0.71),
                    BandParams(kind: .Peak, freq: 3200, gain_db: -1.5, q: 1.0),
                    BandParams(kind: .HighShelf, freq: 7000, gain_db: -2.5, q: 0.71),
                ]
            case "Bright":
                s.bands = [
                    BandParams(kind: .LowShelf, freq: 120, gain_db: -1.0, q: 0.71),
                    BandParams(kind: .HighShelf, freq: 5500, gain_db: 4.0, q: 0.71),
                ]
            case "Late night":
                s.bands = [
                    BandParams(kind: .LowShelf, freq: 90, gain_db: -3.5, q: 0.71),
                    BandParams(kind: .Peak, freq: 1800, gain_db: 2.0, q: 1.0),
                ]
            default:
                s.bands = EqSettings.graphic10Flat().bands
            }
        }
    }

    private var easyModeDeck: some View {
        HStack(spacing: 12) {
            // Tone Knobs Card
            HStack(spacing: 18) {
                StudioKnob(
                    title: "Bass",
                    value: macroGain(minFreq: 20, maxFreq: 180),
                    range: -12...12,
                    defaultValue: 0,
                    unit: "dB",
                    accent: StudioTheme.cyan,
                    size: 56,
                    onBeginEdit: { store.beginUndoGroup() },
                    onChange: { setMacroGain(minFreq: 20, maxFreq: 180, defaultFreq: 100, defaultKind: .LowShelf, target: $0) }
                )
                StudioKnob(
                    title: "Mid",
                    value: macroGain(minFreq: 181, maxFreq: 3000),
                    range: -12...12,
                    defaultValue: 0,
                    unit: "dB",
                    accent: StudioTheme.indigo,
                    size: 56,
                    onBeginEdit: { store.beginUndoGroup() },
                    onChange: { setMacroGain(minFreq: 181, maxFreq: 3000, defaultFreq: 1000, defaultKind: .Peak, target: $0) }
                )
                StudioKnob(
                    title: "Treble",
                    value: macroGain(minFreq: 3001, maxFreq: 20000),
                    range: -12...12,
                    defaultValue: 0,
                    unit: "dB",
                    accent: StudioTheme.amber,
                    size: 56,
                    onBeginEdit: { store.beginUndoGroup() },
                    onChange: { setMacroGain(minFreq: 3001, maxFreq: 20000, defaultFreq: 8000, defaultKind: .HighShelf, target: $0) }
                )
            }
            .studioCard(cornerRadius: 12, padding: 14)

            // Mood Presets & One-Click Enhancers
            VStack(alignment: .leading, spacing: 10) {
                VStack(alignment: .leading, spacing: 6) {
                    Text("MOOD PRESETS")
                        .font(.system(size: 9.5, weight: .bold))
                        .tracking(0.8)
                        .foregroundStyle(StudioTheme.textMuted)
                    HStack(spacing: 6) {
                        ForEach(["Flat", "Bass boost", "Vocal", "Warm", "Bright", "Late night"], id: \.self) { mood in
                            Button {
                                applyMood(mood)
                            } label: {
                                Text(mood)
                                    .font(.system(size: 11.5, weight: .medium))
                                    .foregroundStyle(StudioTheme.textPrimary)
                                    .padding(.horizontal, 10)
                                    .padding(.vertical, 5)
                                    .background(StudioTheme.elevated, in: Capsule())
                                    .overlay(Capsule().stroke(StudioTheme.border, lineWidth: 1))
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }

                VStack(alignment: .leading, spacing: 6) {
                    Text("ONE-CLICK ENHANCERS")
                        .font(.system(size: 9.5, weight: .bold))
                        .tracking(0.8)
                        .foregroundStyle(StudioTheme.textMuted)
                    HStack(spacing: 6) {
                        enhancerPill("Magic Boost", spec: .MagicBoost(MagicBoostParams()))
                        enhancerPill("Loudness (ISO 226)", label: "Loudness", spec: .Loudness(LoudnessParams()))
                        enhancerPill("Bass Enhancer", label: "Sub Bass", spec: .BassEnhancer(BassParams()))
                        enhancerPill("Crossfeed", spec: .Crossfeed(CrossfeedParams()))
                        enhancerPill("Stereo Widener", label: "Wide", spec: .Widener(WidenerParams()))
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .studioCard(cornerRadius: 12, padding: 12)
        }
    }

    private func enhancerPill(_ displayName: String, label: String? = nil, spec: EffectSpec) -> some View {
        let active = store.isBuiltinEffectActive(displayName)
        return Button {
            store.toggleBuiltinEffect(spec: spec)
        } label: {
            HStack(spacing: 5) {
                Circle()
                    .fill(active ? StudioTheme.emerald : StudioTheme.textMuted.opacity(0.4))
                    .frame(width: 6, height: 6)
                Text(label ?? displayName)
                    .font(.system(size: 11.5, weight: active ? .semibold : .medium))
                    .foregroundStyle(active ? StudioTheme.textPrimary : StudioTheme.textSecondary)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 5)
            .background(active ? StudioTheme.emerald.opacity(0.14) : StudioTheme.canvasBg, in: Capsule())
            .overlay(Capsule().stroke(active ? StudioTheme.emerald.opacity(0.45) : StudioTheme.border, lineWidth: 1))
        }
        .buttonStyle(.plain)
    }

    // MARK: Graphic Mode

    private var graphicModeDeck: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 10) {
                ForEach(Array(store.settings.bands.enumerated()), id: \.offset) { idx, band in
                    StudioVerticalFader(
                        freq: band.freq,
                        gainDb: band.gain_db,
                        dbRange: dbRange,
                        enabled: band.enabled,
                        onToggle: { on in store.mutate { if idx < $0.bands.count { $0.bands[idx].enabled = on } } },
                        onBeginEdit: { store.beginUndoGroup() },
                        onChange: { g in store.mutate({ if idx < $0.bands.count { $0.bands[idx].gain_db = g } }, recordUndo: false) }
                    )
                }
            }
            .padding(.vertical, 4)
        }
        .studioCard(cornerRadius: 12, padding: 10)
    }

    // MARK: Parametric Mode

    private var parametricModeDeck: some View {
        VStack(spacing: 8) {
            HStack(spacing: 10) {
                Button {
                    store.showBandsDrawer.toggle()
                } label: {
                    HStack(spacing: 6) {
                        Image(systemName: store.showBandsDrawer ? "chevron.down" : "chevron.right")
                            .font(.system(size: 10, weight: .bold))
                        Text("Bands (\(store.settings.bands.count))")
                            .font(.system(size: 12, weight: .semibold))
                    }
                    .foregroundStyle(StudioTheme.textPrimary)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 5)
                    .background(StudioTheme.surface, in: RoundedRectangle(cornerRadius: 7))
                    .overlay(RoundedRectangle(cornerRadius: 7).stroke(StudioTheme.border, lineWidth: 1))
                }
                .buttonStyle(.plain)

                if let solo = store.settings.solo_band, solo < store.settings.bands.count {
                    Button("Clear Solo #\(solo + 1)") { store.mutate { $0.solo_band = nil } }
                        .buttonStyle(.plain)
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(StudioTheme.amber)
                        .padding(.horizontal, 9)
                        .padding(.vertical, 5)
                        .background(StudioTheme.amber.opacity(0.15), in: Capsule())
                }

                Text("Double-click canvas to add · Scroll on node for Q · Option+drag fine")
                    .font(.system(size: 11))
                    .foregroundStyle(StudioTheme.textMuted)
                    .lineLimit(1)

                Spacer()

                Button {
                    store.mutate { s in
                        guard s.bands.count < 64 else { return }
                        s.bands.append(BandParams(kind: .Peak, freq: 1000, gain_db: 0, q: 1.0))
                    }
                    store.selectedBandIndex = max(0, store.settings.bands.count - 1)
                } label: {
                    Label("Add Band", systemImage: "plus")
                        .font(.system(size: 11.5, weight: .semibold))
                        .foregroundStyle(StudioTheme.bg)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 5)
                        .background(StudioTheme.cyan, in: RoundedRectangle(cornerRadius: 7))
                }
                .buttonStyle(.plain)
            }

            if store.showBandsDrawer {
                ScrollView {
                    VStack(spacing: 5) {
                        ForEach(Array(store.settings.bands.enumerated()), id: \.offset) { idx, band in
                            bandRow(idx: idx, band: band)
                        }
                    }
                }
                .frame(minHeight: 150, maxHeight: 220)
            }
        }
    }

    @ViewBuilder
    private func bandRow(idx: Int, band: BandParams) -> some View {
        let selected = store.selectedBandIndex == idx
        let isSolo = store.settings.solo_band == idx
        HStack(spacing: 10) {
            Button {
                store.mutate { if idx < $0.bands.count { $0.bands[idx].enabled.toggle() } }
            } label: {
                Circle()
                    .fill(band.enabled ? StudioTheme.emerald : StudioTheme.textMuted.opacity(0.4))
                    .frame(width: 9, height: 9)
            }
            .buttonStyle(.plain)

            Text("#\(idx + 1)")
                .font(.system(size: 11, weight: .bold, design: .monospaced))
                .foregroundStyle(selected ? StudioTheme.amber : StudioTheme.textSecondary)
                .frame(width: 28, alignment: .leading)

            Text(band.channel.shortLabel)
                .font(.system(size: 10, weight: .bold, design: .monospaced))
                .foregroundStyle(StudioTheme.textPrimary)
                .padding(.horizontal, 6)
                .padding(.vertical, 2)
                .background(StudioTheme.elevated, in: RoundedRectangle(cornerRadius: 4))

            Text(band.kind.rawValue)
                .font(.system(size: 11.5))
                .foregroundStyle(StudioTheme.textPrimary)
                .frame(width: 78, alignment: .leading)

            Text(formatFreq(band.freq))
                .font(.system(size: 11.5, design: .monospaced))
                .foregroundStyle(StudioTheme.textPrimary)
                .frame(width: 78, alignment: .trailing)

            Text(String(format: "%+.1f dB", band.gain_db))
                .font(.system(size: 11.5, weight: .semibold, design: .monospaced))
                .foregroundStyle(abs(band.gain_db) > 0.05 ? StudioTheme.cyan : StudioTheme.textSecondary)
                .frame(width: 68, alignment: .trailing)

            Text(String(format: "Q %.2f", band.q))
                .font(.system(size: 11, design: .monospaced))
                .foregroundStyle(StudioTheme.textSecondary)
                .frame(width: 56, alignment: .trailing)

            Spacer()

            Button {
                store.mutate { $0.solo_band = ($0.solo_band == idx) ? nil : idx }
            } label: {
                Text("S")
                    .font(.system(size: 10, weight: .bold, design: .monospaced))
                    .foregroundStyle(isSolo ? StudioTheme.bg : StudioTheme.textSecondary)
                    .frame(width: 20, height: 20)
                    .background(isSolo ? StudioTheme.amber : StudioTheme.elevated, in: Circle())
            }
            .buttonStyle(.plain)

            Button {
                store.mutate {
                    guard idx < $0.bands.count else { return }
                    $0.bands.remove(at: idx)
                    if $0.solo_band == idx { $0.solo_band = nil }
                }
                store.selectedBandIndex = store.settings.bands.isEmpty ? nil : max(0, idx - 1)
            } label: {
                Image(systemName: "trash")
                    .font(.system(size: 11))
                    .foregroundStyle(StudioTheme.coral.opacity(0.85))
            }
            .buttonStyle(.plain)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(
            RoundedRectangle(cornerRadius: 8)
                .fill(selected ? StudioTheme.elevated : StudioTheme.surface)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 8)
                .stroke(selected ? StudioTheme.amber.opacity(0.45) : StudioTheme.border, lineWidth: 1)
        )
        .contentShape(Rectangle())
        .onTapGesture { store.selectedBandIndex = idx }
    }

    // MARK: - 2. Effects Section

    private var effectsSection: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Effects Chain")
                    .font(.system(size: 15, weight: .bold))
                    .foregroundStyle(StudioTheme.textPrimary)
                Spacer()
                Button {
                    addEffectFilter = ""
                    if store.audioUnits.isEmpty { store.loadAudioUnits() }
                    addEffectSheet = true
                } label: {
                    Label("Add Effect / AudioUnit", systemImage: "plus")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(StudioTheme.bg)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 6)
                        .background(StudioTheme.cyan, in: RoundedRectangle(cornerRadius: 8))
                }
                .buttonStyle(.plain)
            }

            signalChainStrip

            if store.settings.effects.isEmpty {
                VStack(spacing: 10) {
                    Image(systemName: "sparkles")
                        .font(.system(size: 28))
                        .foregroundStyle(StudioTheme.cyan.opacity(0.7))
                    Text("No effects in signal chain")
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundStyle(StudioTheme.textPrimary)
                    Text("Add Compressor, Bass Enhancer, Crossfeed, Widener, Room Reverb, Exciter, Tube Warmth, Loudness, Magic Boost, or macOS AudioUnits.")
                        .font(.system(size: 12))
                        .foregroundStyle(StudioTheme.textSecondary)
                        .multilineTextAlignment(.center)
                        .frame(maxWidth: 440)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .studioCard(cornerRadius: 12, padding: 20)
            } else {
                ScrollView {
                    LazyVGrid(columns: [GridItem(.flexible(), spacing: 12), GridItem(.flexible(), spacing: 12)], spacing: 12) {
                        ForEach(Array(store.settings.effects.enumerated()), id: \.offset) { idx, eff in
                            effectModuleCard(idx: idx, eff: eff)
                        }
                    }
                    .padding(.bottom, 6)
                }
            }
        }
    }

    private var signalChainStrip: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                chainPill("IN", active: true, fixed: true)
                Image(systemName: "chevron.right").font(.system(size: 9)).foregroundStyle(StudioTheme.textMuted)
                chainPill("EQ", active: !store.settings.bypass, fixed: true)
                ForEach(Array(store.settings.effects.enumerated()), id: \.offset) { idx, eff in
                    Image(systemName: "chevron.right").font(.system(size: 9)).foregroundStyle(StudioTheme.textMuted)
                    Button {
                        store.mutate { if idx < $0.effects.count { $0.effects[idx].isEnabled.toggle() } }
                    } label: {
                        chainPill(eff.displayName, active: eff.isEnabled, fixed: false)
                    }
                    .buttonStyle(.plain)
                }
                Image(systemName: "chevron.right").font(.system(size: 9)).foregroundStyle(StudioTheme.textMuted)
                chainPill("LIM", active: !store.settings.bypass, fixed: true)
            }
            .padding(.horizontal, 4)
        }
        .studioCard(cornerRadius: 10, padding: 8)
    }

    private func chainPill(_ title: String, active: Bool, fixed: Bool) -> some View {
        HStack(spacing: 5) {
            Circle()
                .fill(active ? (fixed ? StudioTheme.cyan : StudioTheme.emerald) : StudioTheme.textMuted.opacity(0.4))
                .frame(width: 6, height: 6)
            Text(title)
                .font(.system(size: 11, weight: .semibold))
                .foregroundStyle(active ? StudioTheme.textPrimary : StudioTheme.textSecondary)
                .lineLimit(1)
        }
        .padding(.horizontal, 9)
        .padding(.vertical, 4)
        .background(StudioTheme.canvasBg, in: Capsule())
        .overlay(Capsule().stroke(active ? StudioTheme.borderStrong : StudioTheme.border, lineWidth: 1))
    }

    @ViewBuilder
    private func effectModuleCard(idx: Int, eff: EffectSpec) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Button {
                    store.mutate { if idx < $0.effects.count { $0.effects[idx].isEnabled.toggle() } }
                } label: {
                    HStack(spacing: 6) {
                        Circle()
                            .fill(eff.isEnabled ? StudioTheme.emerald : StudioTheme.textMuted.opacity(0.4))
                            .frame(width: 8, height: 8)
                        Text(eff.displayName)
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(StudioTheme.textPrimary)
                            .lineLimit(1)
                    }
                }
                .buttonStyle(.plain)

                Spacer()

                if idx > 0 {
                    Button {
                        store.mutate { if idx < $0.effects.count { $0.effects.swapAt(idx, idx - 1) } }
                    } label: {
                        Image(systemName: "chevron.left").font(.system(size: 10, weight: .bold))
                            .foregroundStyle(StudioTheme.textSecondary)
                            .padding(5)
                            .background(StudioTheme.canvasBg, in: Circle())
                    }
                    .buttonStyle(.plain)
                }
                if idx + 1 < store.settings.effects.count {
                    Button {
                        store.mutate { if idx + 1 < $0.effects.count { $0.effects.swapAt(idx, idx + 1) } }
                    } label: {
                        Image(systemName: "chevron.right").font(.system(size: 10, weight: .bold))
                            .foregroundStyle(StudioTheme.textSecondary)
                            .padding(5)
                            .background(StudioTheme.canvasBg, in: Circle())
                    }
                    .buttonStyle(.plain)
                }
                Button {
                    store.mutate { if idx < $0.effects.count { $0.effects.remove(at: idx) } }
                } label: {
                    Image(systemName: "trash")
                        .font(.system(size: 11))
                        .foregroundStyle(StudioTheme.coral.opacity(0.85))
                        .padding(5)
                }
                .buttonStyle(.plain)
            }

            Rectangle().fill(StudioTheme.border).frame(height: 1)
            effectEditor(idx: idx, eff: eff)
        }
        .studioCard(cornerRadius: 12, padding: 12)
        .opacity(eff.isEnabled ? 1.0 : 0.65)
    }

    @ViewBuilder
    private func effectEditor(idx: Int, eff: EffectSpec) -> some View {
        switch eff {
        case .Compressor(let p):
            VStack(spacing: 6) {
                paramSlider("Threshold", value: p.threshold_db, range: -60...0, unit: "dB") { v in store.mutate({ if idx < $0.effects.count { var c = p; c.threshold_db = v; $0.effects[idx] = .Compressor(c) } }, recordUndo: false) }
                paramSlider("Ratio", value: p.ratio, range: 1...20, unit: ":1") { v in store.mutate({ if idx < $0.effects.count { var c = p; c.ratio = v; $0.effects[idx] = .Compressor(c) } }, recordUndo: false) }
                paramSlider("Attack", value: p.attack_ms, range: 0.1...200, unit: "ms") { v in store.mutate({ if idx < $0.effects.count { var c = p; c.attack_ms = v; $0.effects[idx] = .Compressor(c) } }, recordUndo: false) }
                paramSlider("Release", value: p.release_ms, range: 5...2000, unit: "ms") { v in store.mutate({ if idx < $0.effects.count { var c = p; c.release_ms = v; $0.effects[idx] = .Compressor(c) } }, recordUndo: false) }
                paramSlider("Makeup", value: p.makeup_db, range: 0...24, unit: "dB") { v in store.mutate({ if idx < $0.effects.count { var c = p; c.makeup_db = v; $0.effects[idx] = .Compressor(c) } }, recordUndo: false) }
            }
        case .BassEnhancer(let p):
            VStack(spacing: 6) {
                paramSlider("Freq", value: p.freq, range: 30...200, unit: "Hz") { v in store.mutate({ if idx < $0.effects.count { var c = p; c.freq = v; $0.effects[idx] = .BassEnhancer(c) } }, recordUndo: false) }
                paramSlider("Amount", value: p.amount, range: 0...1, unit: "") { v in store.mutate({ if idx < $0.effects.count { var c = p; c.amount = v; $0.effects[idx] = .BassEnhancer(c) } }, recordUndo: false) }
            }
        case .Crossfeed(let p):
            VStack(spacing: 6) {
                paramSlider("Level", value: p.level_db, range: -20...0, unit: "dB") { v in store.mutate({ if idx < $0.effects.count { var c = p; c.level_db = v; $0.effects[idx] = .Crossfeed(c) } }, recordUndo: false) }
                paramSlider("Cutoff", value: p.cutoff, range: 200...2000, unit: "Hz") { v in store.mutate({ if idx < $0.effects.count { var c = p; c.cutoff = v; $0.effects[idx] = .Crossfeed(c) } }, recordUndo: false) }
            }
        case .Widener(let p):
            paramSlider("Width", value: p.width, range: 0...2, unit: "x") { v in store.mutate({ if idx < $0.effects.count { var c = p; c.width = v; $0.effects[idx] = .Widener(c) } }, recordUndo: false) }
        case .Room(let p):
            VStack(spacing: 6) {
                HStack {
                    Text("Preset").font(.system(size: 11)).foregroundStyle(StudioTheme.textSecondary).frame(width: 78, alignment: .leading)
                    Menu("Choose Room…") {
                        ForEach(RoomParams.presets, id: \.0) { name, preset in
                            Button(name) {
                                store.mutate { if idx < $0.effects.count { var r = preset; r.enabled = p.enabled; $0.effects[idx] = .Room(r) } }
                            }
                        }
                    }
                    .menuStyle(.borderlessButton)
                    Spacer()
                }
                paramSlider("Size", value: p.size, range: 0.3...3.0, unit: "") { v in store.mutate({ if idx < $0.effects.count { var c = p; c.size = v; $0.effects[idx] = .Room(c) } }, recordUndo: false) }
                paramSlider("RT60", value: p.rt60_s, range: 0.1...10.0, unit: "s") { v in store.mutate({ if idx < $0.effects.count { var c = p; c.rt60_s = v; $0.effects[idx] = .Room(c) } }, recordUndo: false) }
                paramSlider("Damping", value: p.damping, range: 0...1, unit: "") { v in store.mutate({ if idx < $0.effects.count { var c = p; c.damping = v; $0.effects[idx] = .Room(c) } }, recordUndo: false) }
                paramSlider("Pre-delay", value: p.predelay_ms, range: 0...150, unit: "ms") { v in store.mutate({ if idx < $0.effects.count { var c = p; c.predelay_ms = v; $0.effects[idx] = .Room(c) } }, recordUndo: false) }
                paramSlider("Mix", value: p.mix, range: 0...1, unit: "") { v in store.mutate({ if idx < $0.effects.count { var c = p; c.mix = v; $0.effects[idx] = .Room(c) } }, recordUndo: false) }
            }
        case .Exciter(let p):
            VStack(spacing: 6) {
                paramSlider("Freq", value: p.freq, range: 2000...12000, unit: "Hz") { v in store.mutate({ if idx < $0.effects.count { var c = p; c.freq = v; $0.effects[idx] = .Exciter(c) } }, recordUndo: false) }
                paramSlider("Amount", value: p.amount, range: 0...1, unit: "") { v in store.mutate({ if idx < $0.effects.count { var c = p; c.amount = v; $0.effects[idx] = .Exciter(c) } }, recordUndo: false) }
            }
        case .Tube(let p):
            VStack(spacing: 6) {
                paramSlider("Drive", value: p.drive, range: 0...1, unit: "") { v in store.mutate({ if idx < $0.effects.count { var c = p; c.drive = v; $0.effects[idx] = .Tube(c) } }, recordUndo: false) }
                paramSlider("Mix", value: p.mix, range: 0...1, unit: "") { v in store.mutate({ if idx < $0.effects.count { var c = p; c.mix = v; $0.effects[idx] = .Tube(c) } }, recordUndo: false) }
            }
        case .Loudness(let p):
            paramSlider("Amount", value: p.amount, range: 0...1, unit: "") { v in store.mutate({ if idx < $0.effects.count { var c = p; c.amount = v; $0.effects[idx] = .Loudness(c) } }, recordUndo: false) }
        case .MagicBoost(let p):
            VStack(spacing: 6) {
                paramSlider("Amount", value: p.amount, range: 0...1, unit: "") { v in store.mutate({ if idx < $0.effects.count { var c = p; c.amount = v; $0.effects[idx] = .MagicBoost(c) } }, recordUndo: false) }
                paramSlider("Clarity", value: p.clarity, range: 0...1, unit: "") { v in store.mutate({ if idx < $0.effects.count { var c = p; c.clarity = v; $0.effects[idx] = .MagicBoost(c) } }, recordUndo: false) }
            }
        case .AudioUnit(let a):
            VStack(spacing: 6) {
                ForEach(Array(a.params.enumerated()), id: \.offset) { pi, prm in
                    paramSlider(prm.name, value: prm.value, range: prm.min...max(prm.max, prm.min + 0.001), unit: "") { v in
                        store.mutate({
                            guard idx < $0.effects.count else { return }
                            var copy = a
                            if pi < copy.params.count { copy.params[pi].value = v }
                            $0.effects[idx] = .AudioUnit(copy)
                        }, recordUndo: false)
                    }
                }
            }
        }
    }

    private func paramSlider(_ title: String, value: Double, range: ClosedRange<Double>, unit: String, onChange: @escaping (Double) -> Void) -> some View {
        HStack(spacing: 8) {
            Text(title)
                .font(.system(size: 11))
                .foregroundStyle(StudioTheme.textSecondary)
                .lineLimit(1)
                .frame(width: 78, alignment: .leading)
            StudioHorizontalSlider(
                value: value,
                range: range,
                accent: StudioTheme.cyan,
                height: 14,
                onBeginEdit: { store.beginUndoGroup() },
                onChange: onChange
            )
            Text(unit.isEmpty ? String(format: "%.2f", value) : String(format: "%.2f %@", value, unit))
                .font(.system(size: 10.5, design: .monospaced))
                .foregroundStyle(StudioTheme.textPrimary)
                .frame(width: 68, alignment: .trailing)
        }
    }

    // MARK: - 3. Apps Section

    private var appsSection: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Per-App Audio Mixer")
                .font(.system(size: 15, weight: .bold))
                .foregroundStyle(StudioTheme.textPrimary)

            if store.apps.isEmpty {
                VStack(spacing: 8) {
                    Image(systemName: "speaker.wave.2")
                        .font(.system(size: 28))
                        .foregroundStyle(StudioTheme.textMuted)
                    Text("No active audio apps detected")
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundStyle(StudioTheme.textPrimary)
                    Text("Play audio in any app (Spotify, Chrome, Safari, Discord) to adjust or boost its independent volume here.")
                        .font(.system(size: 12))
                        .foregroundStyle(StudioTheme.textSecondary)
                        .multilineTextAlignment(.center)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .studioCard(cornerRadius: 12, padding: 20)
            } else {
                ScrollView {
                    VStack(spacing: 8) {
                        ForEach(store.apps) { app in
                            appMixerRow(app)
                        }
                    }
                }
            }
        }
    }

    private func appMixerRow(_ app: AppInfo) -> some View {
        let muted = app.controlled && app.gain == 0
        return HStack(spacing: 12) {
            Image(nsImage: store.icon(for: app))
                .resizable()
                .frame(width: 32, height: 32)
                .clipShape(RoundedRectangle(cornerRadius: 7))

            VStack(alignment: .leading, spacing: 2) {
                Text(app.label)
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(StudioTheme.textPrimary)
                    .lineLimit(1)
                HStack(spacing: 5) {
                    Circle().fill(app.running ? StudioTheme.emerald : StudioTheme.textMuted.opacity(0.4)).frame(width: 6, height: 6)
                    Text(app.running ? "Playing" : "Idle")
                        .font(.system(size: 10.5))
                        .foregroundStyle(app.running ? StudioTheme.emerald : StudioTheme.textMuted)
                }
            }
            .frame(width: 140, alignment: .leading)

            StudioHorizontalSlider(
                value: app.gain,
                range: 0.0...2.0,
                defaultValue: 1.0,
                accent: app.gain > 1.02 ? StudioTheme.amber : StudioTheme.cyan,
                height: 16,
                onBeginEdit: {},
                onChange: { g in store.setAppVolume(key: app.key, gain: g) }
            )

            Text("\(Int((app.gain * 100).rounded()))%")
                .font(.system(size: 11.5, weight: .semibold, design: .monospaced))
                .foregroundStyle(app.gain > 1.02 ? StudioTheme.amber : StudioTheme.textPrimary)
                .frame(width: 44, alignment: .trailing)

            HStack(spacing: 4) {
                quickPctButton("100%", active: abs(app.gain - 1.0) < 0.02) { store.setAppVolume(key: app.key, gain: 1.0) }
                quickPctButton("150%", active: abs(app.gain - 1.5) < 0.02) { store.setAppVolume(key: app.key, gain: 1.5) }
                quickPctButton("200%", active: abs(app.gain - 2.0) < 0.02) { store.setAppVolume(key: app.key, gain: 2.0) }
            }

            Button {
                store.toggleAppMute(app)
            } label: {
                Text(muted ? "Unmute" : "Mute")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(muted ? .white : StudioTheme.textPrimary)
                    .padding(.horizontal, 9)
                    .padding(.vertical, 5)
                    .background(muted ? StudioTheme.coral : StudioTheme.elevated, in: RoundedRectangle(cornerRadius: 6))
            }
            .buttonStyle(.plain)

            if app.controlled {
                Button("Clear") { store.clearApp(key: app.key) }
                    .buttonStyle(.plain)
                    .font(.system(size: 11))
                    .foregroundStyle(StudioTheme.textSecondary)
            }
        }
        .studioCard(cornerRadius: 11, padding: 10)
    }

    private func quickPctButton(_ label: String, active: Bool, action: @escaping () -> Void) -> some View {
        Button(label, action: action)
            .buttonStyle(.plain)
            .font(.system(size: 10, weight: .semibold, design: .monospaced))
            .foregroundStyle(active ? StudioTheme.cyan : StudioTheme.textSecondary)
            .padding(.horizontal, 6)
            .padding(.vertical, 4)
            .background(active ? StudioTheme.cyan.opacity(0.14) : StudioTheme.canvasBg, in: RoundedRectangle(cornerRadius: 5))
    }

    // MARK: - 4. Profiles Section (AutoEQ + Presets + Outputs)

    private var profilesSection: some View {
        VStack(spacing: 12) {
            autoEqCard

            HStack(spacing: 12) {
                savedPresetsCard
                outputsCard
            }
        }
    }

    private var autoEqCard: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Label("AutoEQ Headphone Finder", systemImage: "headphones")
                    .font(.system(size: 13.5, weight: .bold))
                    .foregroundStyle(StudioTheme.textPrimary)
                Spacer()
                if store.autoEqSearching { ProgressView().scaleEffect(0.55) }
            }

            HStack(spacing: 8) {
                TextField("Search 5,000+ headphones (e.g. HD 650, AirPods Pro, DT 770)…", text: $autoEqQuery)
                    .textFieldStyle(.plain)
                    .font(.system(size: 12.5))
                    .padding(.horizontal, 10)
                    .padding(.vertical, 7)
                    .background(StudioTheme.canvasBg, in: RoundedRectangle(cornerRadius: 8))
                    .overlay(RoundedRectangle(cornerRadius: 8).stroke(StudioTheme.border, lineWidth: 1))
                    .onSubmit { store.searchAutoEq(autoEqQuery) }

                Button {
                    store.searchAutoEq(autoEqQuery)
                } label: {
                    Text("Search")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(StudioTheme.bg)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 7)
                        .background(StudioTheme.cyan, in: RoundedRectangle(cornerRadius: 8))
                }
                .buttonStyle(.plain)
                .disabled(autoEqQuery.trimmingCharacters(in: .whitespaces).isEmpty)
            }

            if !store.autoEqHits.isEmpty {
                ScrollView {
                    VStack(spacing: 5) {
                        ForEach(store.autoEqHits) { hit in
                            HStack(spacing: 10) {
                                VStack(alignment: .leading, spacing: 1) {
                                    Text(hit.name).font(.system(size: 12, weight: .semibold)).foregroundStyle(StudioTheme.textPrimary)
                                    Text("by \(hit.source)").font(.system(size: 10.5)).foregroundStyle(StudioTheme.textSecondary)
                                }
                                Spacer()
                                Button("Apply") { store.applyAutoEq(hit) }
                                    .buttonStyle(.plain)
                                    .font(.system(size: 11, weight: .semibold))
                                    .foregroundStyle(StudioTheme.textPrimary)
                                    .padding(.horizontal, 9)
                                    .padding(.vertical, 5)
                                    .background(StudioTheme.elevated, in: RoundedRectangle(cornerRadius: 6))

                                Button("Apply & Bind") { store.applyAndBindAutoEq(hit) }
                                    .buttonStyle(.plain)
                                    .font(.system(size: 11, weight: .semibold))
                                    .foregroundStyle(StudioTheme.bg)
                                    .padding(.horizontal, 9)
                                    .padding(.vertical, 5)
                                    .background(StudioTheme.cyan, in: RoundedRectangle(cornerRadius: 6))
                            }
                            .padding(.horizontal, 10)
                            .padding(.vertical, 6)
                            .background(StudioTheme.canvasBg, in: RoundedRectangle(cornerRadius: 8))
                        }
                    }
                }
                .frame(maxHeight: 155)
            }
        }
        .studioCard(cornerRadius: 12, padding: 12)
    }

    private var savedPresetsCard: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("Saved Presets")
                    .font(.system(size: 13.5, weight: .bold))
                    .foregroundStyle(StudioTheme.textPrimary)
                Spacer()
                Toggle("Keep FX", isOn: $store.keepEffectsOnPresetLoad)
                    .toggleStyle(.checkbox)
                    .font(.system(size: 11))
                    .foregroundStyle(StudioTheme.textSecondary)
            }

            ScrollView {
                VStack(spacing: 5) {
                    ForEach(store.presets, id: \.self) { name in
                        let active = store.status?.active_preset == name
                        HStack(spacing: 6) {
                            Text(name)
                                .font(.system(size: 12, weight: active ? .bold : .medium))
                                .foregroundStyle(active ? StudioTheme.cyan : StudioTheme.textPrimary)
                                .lineLimit(1)
                            Spacer()
                            scopeButton("All") { store.loadPreset(name, scope: "all") }
                            scopeButton("EQ") { store.loadPreset(name, scope: "eq_only") }
                            scopeButton("FX") { store.loadPreset(name, scope: "fx_only") }
                            Button {
                                store.deletePreset(name)
                            } label: {
                                Image(systemName: "trash").font(.system(size: 10.5)).foregroundStyle(StudioTheme.coral.opacity(0.8))
                            }
                            .buttonStyle(.plain)
                        }
                        .padding(.horizontal, 9)
                        .padding(.vertical, 6)
                        .background(active ? StudioTheme.elevated : StudioTheme.canvasBg, in: RoundedRectangle(cornerRadius: 7))
                    }
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .studioCard(cornerRadius: 12, padding: 12)
    }

    private func scopeButton(_ label: String, action: @escaping () -> Void) -> some View {
        Button(label, action: action)
            .buttonStyle(.plain)
            .font(.system(size: 10, weight: .semibold, design: .monospaced))
            .foregroundStyle(StudioTheme.textPrimary)
            .padding(.horizontal, 6)
            .padding(.vertical, 3)
            .background(StudioTheme.elevated, in: RoundedRectangle(cornerRadius: 5))
    }

    private var outputsCard: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Audio Outputs & Auto-Bind")
                .font(.system(size: 13.5, weight: .bold))
                .foregroundStyle(StudioTheme.textPrimary)

            ScrollView {
                VStack(spacing: 6) {
                    ForEach(store.outputs) { out in
                        HStack(spacing: 8) {
                            Image(systemName: out.is_default ? "checkmark.circle.fill" : "circle")
                                .foregroundStyle(out.is_default ? StudioTheme.emerald : StudioTheme.textMuted)
                            VStack(alignment: .leading, spacing: 1) {
                                Text(out.name)
                                    .font(.system(size: 12, weight: .semibold))
                                    .foregroundStyle(StudioTheme.textPrimary)
                                    .lineLimit(1)
                                Text(out.uid)
                                    .font(.system(size: 9.5, design: .monospaced))
                                    .foregroundStyle(StudioTheme.textMuted)
                                    .lineLimit(1)
                            }
                            Spacer()
                            Menu(store.deviceProfiles[out.uid] ?? "Auto-Preset") {
                                Button("None") { store.setDeviceProfile(uid: out.uid, preset: nil) }
                                Divider()
                                ForEach(store.presets, id: \.self) { p in
                                    Button(p) { store.setDeviceProfile(uid: out.uid, preset: p) }
                                }
                            }
                            .menuStyle(.borderlessButton)
                            .frame(maxWidth: 110)

                            if !out.is_default {
                                Button("Use") { store.setOutput(out.uid) }
                                    .buttonStyle(.plain)
                                    .font(.system(size: 10.5, weight: .semibold))
                                    .foregroundStyle(StudioTheme.bg)
                                    .padding(.horizontal, 8)
                                    .padding(.vertical, 4)
                                    .background(StudioTheme.cyan, in: RoundedRectangle(cornerRadius: 5))
                            }
                        }
                        .padding(.horizontal, 9)
                        .padding(.vertical, 6)
                        .background(out.is_default ? StudioTheme.elevated : StudioTheme.canvasBg, in: RoundedRectangle(cornerRadius: 7))
                    }
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .studioCard(cornerRadius: 12, padding: 12)
    }

    // MARK: - Right Master Strip

    private var rightMasterStrip: some View {
        VStack(spacing: 12) {
            VerticalStereoMeterView(store: store)
                .frame(maxHeight: .infinity)

            VStack(alignment: .leading, spacing: 12) {
                Text("MASTER")
                    .font(.system(size: 10, weight: .bold))
                    .tracking(0.8)
                    .foregroundStyle(StudioTheme.textSecondary)

                VStack(alignment: .leading, spacing: 5) {
                    HStack {
                        Text("Preamp").font(.system(size: 11.5)).foregroundStyle(StudioTheme.textSecondary)
                        Spacer()
                        Text(String(format: "%+.1f dB", BiquadEval.effectivePreampDb(store.settings, sampleRate: store.status?.sample_rate ?? 48_000)))
                            .font(.system(size: 11.5, weight: .semibold, design: .monospaced))
                            .foregroundStyle(StudioTheme.cyan)
                    }
                    StudioHorizontalSlider(
                        value: store.settings.preamp_db,
                        range: -24...12,
                        defaultValue: 0,
                        bipolar: true,
                        accent: StudioTheme.cyan,
                        height: 15,
                        onBeginEdit: { store.beginUndoGroup() },
                        onChange: { v in store.mutate({ $0.auto_preamp = false; $0.preamp_db = (v * 2).rounded() / 2 }, recordUndo: false) }
                    )
                    Toggle("Auto-Preamp", isOn: Binding(
                        get: { store.settings.auto_preamp },
                        set: { v in store.mutate { $0.auto_preamp = v } }
                    ))
                    .toggleStyle(.checkbox)
                    .font(.system(size: 11))
                    .foregroundStyle(StudioTheme.textSecondary)
                }

                VStack(alignment: .leading, spacing: 5) {
                    HStack {
                        Text("Balance").font(.system(size: 11.5)).foregroundStyle(StudioTheme.textSecondary)
                        Spacer()
                        Text(String(format: "%+.2f", store.settings.balance))
                            .font(.system(size: 11.5, weight: .semibold, design: .monospaced))
                            .foregroundStyle(StudioTheme.textPrimary)
                    }
                    StudioHorizontalSlider(
                        value: store.settings.balance,
                        range: -1...1,
                        defaultValue: 0,
                        bipolar: true,
                        accent: StudioTheme.indigo,
                        height: 15,
                        onBeginEdit: { store.beginUndoGroup() },
                        onChange: { v in store.mutate({ $0.balance = (v * 20).rounded() / 20 }, recordUndo: false) }
                    )
                }

                VStack(alignment: .leading, spacing: 5) {
                    HStack {
                        Text("Ceiling").font(.system(size: 11.5)).foregroundStyle(StudioTheme.textSecondary)
                        Spacer()
                        Text(String(format: "%+.1f dB", store.settings.limiter_ceiling_db))
                            .font(.system(size: 11.5, weight: .semibold, design: .monospaced))
                            .foregroundStyle(StudioTheme.amber)
                    }
                    StudioHorizontalSlider(
                        value: store.settings.limiter_ceiling_db,
                        range: -12...6,
                        defaultValue: -0.3,
                        accent: StudioTheme.amber,
                        height: 15,
                        onBeginEdit: { store.beginUndoGroup() },
                        onChange: { v in store.mutate({ $0.limiter_ceiling_db = (v * 10).rounded() / 10 }, recordUndo: false) }
                    )
                }
            }
            .studioCard(cornerRadius: 12, padding: 12)
        }
        .padding(12)
    }

    private var savePresetSheet: some View {
        VStack(spacing: 14) {
            Text("Save Preset")
                .font(.system(size: 15, weight: .bold))
                .foregroundStyle(StudioTheme.textPrimary)
            TextField("Preset name", text: $presetName)
                .textFieldStyle(.plain)
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
                .background(StudioTheme.canvasBg, in: RoundedRectangle(cornerRadius: 8))
                .overlay(RoundedRectangle(cornerRadius: 8).stroke(StudioTheme.border, lineWidth: 1))
                .frame(width: 260)
            HStack(spacing: 10) {
                Button("Cancel") { savePrompt = false }
                    .buttonStyle(.plain)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .background(StudioTheme.surface, in: RoundedRectangle(cornerRadius: 7))
                Button("Save") {
                    let name = presetName.trimmingCharacters(in: .whitespaces)
                    if !name.isEmpty { store.savePreset(name) }
                    savePrompt = false
                }
                .buttonStyle(.plain)
                .foregroundStyle(StudioTheme.bg)
                .fontWeight(.semibold)
                .padding(.horizontal, 14)
                .padding(.vertical, 6)
                .background(StudioTheme.cyan, in: RoundedRectangle(cornerRadius: 7))
            }
        }
        .padding(22)
        .background(StudioTheme.bg)
        .preferredColorScheme(.dark)
    }
}

struct AddEffectSheet: View {
    @Bindable var store: EqxStore
    @Binding var filter: String
    @Binding var isPresented: Bool

    private let builtins: [(String, String, EffectSpec)] = [
        ("Compressor", "Dynamics & punch", .Compressor(CompressorParams())),
        ("Bass Enhancer", "Sub harmonics", .BassEnhancer(BassParams())),
        ("Crossfeed", "Headphone speaker staging (ITD)", .Crossfeed(CrossfeedParams())),
        ("Stereo Widener", "Mid/Side width", .Widener(WidenerParams())),
        ("Room Reverb", "Algorithmic FDN room", .Room(RoomParams())),
        ("Exciter", "Upper harmonic air & sparkle", .Exciter(ExciterParams())),
        ("Tube Warmth", "2nd-harmonic analog saturation", .Tube(TubeParams())),
        ("Loudness (ISO 226)", "Low-volume equal loudness contour", .Loudness(LoudnessParams())),
        ("Magic Boost", "3-band dynamic speaker & clarity enhancer", .MagicBoost(MagicBoostParams())),
    ]

    var body: some View {
        VStack(spacing: 12) {
            HStack {
                Text("Add Effect or AudioUnit")
                    .font(.system(size: 15, weight: .bold))
                    .foregroundStyle(StudioTheme.textPrimary)
                Spacer()
                if store.audioUnitsLoading { ProgressView().scaleEffect(0.6) }
                Button("Close") { isPresented = false }
                    .buttonStyle(.plain)
                    .foregroundStyle(StudioTheme.textSecondary)
            }

            TextField("Filter effects…", text: $filter)
                .textFieldStyle(.plain)
                .padding(.horizontal, 10)
                .padding(.vertical, 7)
                .background(StudioTheme.canvasBg, in: RoundedRectangle(cornerRadius: 8))
                .overlay(RoundedRectangle(cornerRadius: 8).stroke(StudioTheme.border, lineWidth: 1))

            ScrollView {
                VStack(alignment: .leading, spacing: 10) {
                    Text("BUILT-IN AUDIO ENHANCEMENTS")
                        .font(.system(size: 10, weight: .bold))
                        .tracking(0.8)
                        .foregroundStyle(StudioTheme.textMuted)
                    ForEach(builtins.filter { filter.isEmpty || $0.0.localizedCaseInsensitiveContains(filter) || $0.1.localizedCaseInsensitiveContains(filter) }, id: \.0) { name, desc, spec in
                        HStack {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(name).font(.system(size: 12.5, weight: .semibold)).foregroundStyle(StudioTheme.textPrimary)
                                Text(desc).font(.system(size: 11)).foregroundStyle(StudioTheme.textSecondary)
                            }
                            Spacer()
                            Button("Add") {
                                store.mutate { if $0.effects.count < 16 { $0.effects.append(spec) } }
                                isPresented = false
                            }
                            .buttonStyle(.plain)
                            .font(.system(size: 11.5, weight: .semibold))
                            .foregroundStyle(StudioTheme.bg)
                            .padding(.horizontal, 11)
                            .padding(.vertical, 5)
                            .background(StudioTheme.cyan, in: RoundedRectangle(cornerRadius: 6))
                        }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 7)
                        .background(StudioTheme.surface, in: RoundedRectangle(cornerRadius: 8))
                    }

                    Text("MACOS AUDIOUNITS")
                        .font(.system(size: 10, weight: .bold))
                        .tracking(0.8)
                        .foregroundStyle(StudioTheme.textMuted)
                        .padding(.top, 4)
                    ForEach(store.audioUnits.filter { filter.isEmpty || $0.name.localizedCaseInsensitiveContains(filter) }) { au in
                        HStack {
                            Text(au.name).font(.system(size: 12)).foregroundStyle(StudioTheme.textPrimary)
                            Spacer()
                            Button("Add") {
                                store.addAudioUnit(au)
                                isPresented = false
                            }
                            .buttonStyle(.plain)
                            .font(.system(size: 11.5, weight: .semibold))
                            .foregroundStyle(StudioTheme.textPrimary)
                            .padding(.horizontal, 10)
                            .padding(.vertical, 5)
                            .background(StudioTheme.elevated, in: RoundedRectangle(cornerRadius: 6))
                        }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 7)
                        .background(StudioTheme.surface, in: RoundedRectangle(cornerRadius: 8))
                    }
                }
            }
            .frame(width: 460, height: 360)
        }
        .padding(18)
        .background(StudioTheme.bg)
        .preferredColorScheme(.dark)
    }
}
