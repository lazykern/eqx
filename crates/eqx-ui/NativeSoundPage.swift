import AppKit
import SwiftUI

struct NativeSoundPage: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NativeUiState
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var showTypePicker = false
    @State private var fadedFeedbackId: UUID? = nil
    @State private var fadeTask: Task<Void, Never>? = nil
    @State private var tstatHovering = false

    private var mode: SoundMode { store.eqType.soundMode }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                if store.engine.state == .error {
                    nativeProblemBanner(title: "eqx stopped with an error", detail: store.engine.message ?? "Sound plays unprocessed.", actionTitle: "Restart eqx") {
                        store.perform(.restartDaemon)
                    }
                } else if store.engine.state == .no_permission {
                    nativeProblemBanner(title: "eqx can't hear your Mac's audio yet", detail: "Allow eqx in System Settings › Privacy & Security › Screen & System Audio Recording.", actionTitle: "Open System Settings") {
                        store.perform(.openPrivacySettings)
                    }
                }

                HStack(spacing: 8) {
                    Text("EQ type")
                        .font(.system(size: 13))
                        .foregroundStyle(.secondary)
                        .frame(width: 62, alignment: .leading)
                    Text(store.eqType.label)
                        .font(.system(size: 13, weight: .semibold))
                    if !store.isEqPlaying {
                        Text("(\(store.eqOffReason))")
                            .font(.system(size: 13))
                            .foregroundStyle(.secondary)
                    }
                    Button("Change…") {
                        showTypePicker = true
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .disabled(!store.connected)
                    .padding(.leading, 4)
                    .popover(isPresented: $showTypePicker, arrowEdge: .bottom) {
                        NativeEqTypePickerPopover(store: store, isPresented: $showTypePicker)
                    }
                    Spacer(minLength: 0)
                    Toggle("EQ", isOn: Binding(get: { !store.settings.eq_bypass }, set: store.setEqEnabled))
                        .toggleStyle(.switch)
                        .controlSize(.small)
                        .disabled(!store.canToggleProcessingStages)
                        .help("Bypass only the EQ, keeping its settings")
                }
                .frame(minHeight: 26)

                let activeFeedback = (store.typeFeedback != nil && fadedFeedbackId != store.typeFeedback?.id) ? store.typeFeedback : nil
                HStack(spacing: 4) {
                    if let fb = activeFeedback {
                        Text(fb.nativeMessage)
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                        if fb.canUndo {
                            Button {
                                store.undo()
                            } label: {
                                Text("Undo")
                                    .font(.system(size: 12))
                                    .underline()
                                    .foregroundStyle(.primary)
                            }
                            .buttonStyle(.borderless)
                        }
                    }
                    Spacer(minLength: 0)
                }
                .padding(.leading, 70)
                .frame(minHeight: 22)
                .opacity(activeFeedback == nil ? 0 : 1)
                .animation(reduceMotion ? nil : .easeOut(duration: 0.3), value: fadedFeedbackId)
                .onHover { tstatHovering = $0 }
                .padding(.bottom, 4)

                NativeEqGraphView(store: store, ui: ui)
                    .frame(height: 256)

                modeArea

                VStack(alignment: .leading, spacing: 0) {
                    NativeSectionHeader("Output")
                    outputCard

                    NativeSectionHeader("Effects") {
                        if store.settings.effects_bypass {
                            Text("Bypassed").font(.system(size: 12)).foregroundStyle(.secondary)
                        }
                        Button("Edit Effects…") {
                            NotificationCenter.default.post(name: .eqxSelectPage, object: Page.effects)
                        }
                        .buttonStyle(.borderless)
                        .font(.system(size: 12))
                    }
                    effectsSummaryCard
                }
                .frame(maxWidth: 760)
                .frame(maxWidth: .infinity, alignment: .center)
            }
            .padding(.horizontal, 20)
            .padding(.top, 14)
            .padding(.bottom, 20)
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            liveOutputBar
        }
        .onChange(of: ui.openTypePickerTrigger) { _, _ in
            if store.connected { showTypePicker = true }
        }
        .onChange(of: store.typeFeedback?.id) { _, newId in
            fadeTask?.cancel()
            fadedFeedbackId = nil
            guard let newId else { return }
            fadeTask = Task {
                try? await Task.sleep(for: .seconds(4.0))
                while !Task.isCancelled && tstatHovering {
                    try? await Task.sleep(for: .seconds(1.0))
                }
                guard !Task.isCancelled else { return }
                await MainActor.run {
                    if reduceMotion {
                        fadedFeedbackId = newId
                    } else {
                        withAnimation(.easeOut(duration: 0.3)) {
                            fadedFeedbackId = newId
                        }
                    }
                }
                try? await Task.sleep(for: .seconds(0.35))
                if !Task.isCancelled {
                    await MainActor.run {
                        if store.typeFeedback?.id == newId {
                            store.typeFeedback = nil
                        }
                    }
                }
            }
        }
    }

    private func nativeProblemBanner(title: String, detail: String, actionTitle: String, action: @escaping () -> Void) -> some View {
        NativeCard {
            HStack(spacing: 12) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .font(.system(size: 20))
                    .foregroundStyle(.orange)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(.system(size: 13, weight: .semibold))
                    Text(detail).font(.system(size: 12)).foregroundStyle(.secondary)
                }
                Spacer()
                Button(actionTitle, action: action)
            }
            .padding(12)
        }
        .padding(.bottom, 12)
    }

    // MARK: - Mode Area

    @ViewBuilder
    private var modeArea: some View {
        if mode == .simple {
            VStack(alignment: .leading, spacing: 0) {
                editorHeader("Simple EQ")
                NativeCard {
                    let roles: [(String, String, FilterType, Double)] = [
                        ("Bass", "Low shelf, 100 Hz", .LowShelf, 100),
                        ("Mids", "Bell, 1 kHz", .Peak, 1000),
                        ("Treble", "High shelf, 8 kHz", .HighShelf, 8000),
                    ]
                    ForEach(0..<3, id: \.self) { i in
                        if i > 0 { NativeRowDivider() }
                        let gain = i < store.settings.bands.count ? store.settings.bands[i].gain_db : 0.0
                        NativeRow {
                            Text(roles[i].0).frame(width: 64, alignment: .leading)
                            Text(roles[i].1).font(.system(size: 11)).foregroundStyle(.secondary).frame(width: 110, alignment: .leading)
                            Slider(value: Binding(get: { gain }, set: { v in
                                let snapped = (v * 2).rounded() / 2
                                store.mutate { s in
                                    while s.bands.count < 3 {
                                        let r = roles[s.bands.count]
                                        let role: BandRole = s.bands.count == 0 ? .bass : (s.bands.count == 1 ? .mid : .treble)
                                        s.bands.append(BandParams(kind: r.2, freq: r.3, gain_db: 0, q: 0.71, role: role))
                                    }
                                    s.bands[i].gain_db = snapped
                                }
                            }), in: -12...12)
                            .tint(NativeColors.accent())
                            .accessibilityLabel(roles[i].0)
                            .accessibilityValue(NormalFormat.db(gain))
                            NativeEditableValue(
                                displayText: NormalFormat.db(gain),
                                editInitialText: String(format: "%.1f", gain),
                                width: 66,
                                onCommitNumber: { v in
                                    store.mutate { s in if i < s.bands.count { s.bands[i].gain_db = v.clamped(to: -12...12) } }
                                },
                                onReset: {
                                    store.mutate { s in if i < s.bands.count { s.bands[i].gain_db = 0 } }
                                }
                            )
                        }
                    }
                }
            }
            .frame(maxWidth: 760)
            .frame(maxWidth: .infinity, alignment: .center)
        } else if mode == .graphic {
            let count = store.eqType.graphicCount ?? 10
            VStack(alignment: .leading, spacing: 0) {
                editorHeader("Graphic EQ, \(count) bands")

                if ui.graphicLockHintUntil > Date() {
                    HStack(spacing: 6) {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .foregroundStyle(NativeColors.amberText(for: colorScheme))
                        Text("Frequencies are fixed in Graphic. Use Copy to Parametric to move bands.")
                            .font(.system(size: 12))
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    .background(NativeColors.fillBg(for: colorScheme))
                    .clipShape(RoundedRectangle(cornerRadius: 8))
                    .padding(.bottom, 8)
                }

                NativeCard {
                    NativeGraphicSliders(store: store, ui: ui)
                }

                HStack(spacing: 4) {
                    Text(store.settings.graphic_compensation
                         ? "The curve meets each slider. Frequencies are fixed; use Copy to Parametric to move bands."
                         : "Match sliders exactly is off in Settings, so neighbouring bands add up and the actual value under a slider can differ from it.")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                    if !store.settings.graphic_compensation {
                        Button("Change in Settings") {
                            NotificationCenter.default.post(name: .eqxOpenSettings, object: nil)
                        }
                        .buttonStyle(.borderless)
                        .font(.system(size: 11))
                    }
                }
                .padding(.horizontal, 12)
                .padding(.top, 7)
            }
        } else {
            let bands = store.settings.bands
            VStack(alignment: .leading, spacing: 0) {
                editorHeader("Parametric EQ") {
                    Text("\(bands.count) band\(bands.count == 1 ? "" : "s")")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                }
                NativeCard {
                    // Table header
                    HStack(spacing: 6) {
                        Text("").frame(width: 24)
                        Text("#").frame(width: 24, alignment: .leading)
                        Text("Type").frame(minWidth: 100, maxWidth: .infinity, alignment: .leading)
                        Text("Frequency").frame(width: 84, alignment: .trailing)
                        Text("Gain").frame(width: 72, alignment: .trailing)
                        Text("Q").frame(width: 58, alignment: .trailing)
                        Text("Channels").frame(width: 90, alignment: .leading)
                    }
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 12)
                    .frame(height: 26)
                    NativeRowDivider()

                    if bands.isEmpty {
                        NativeRow {
                            Text("No bands. Double-click the graph to add one.")
                                .font(.system(size: 12))
                                .foregroundStyle(.secondary)
                        }
                    } else {
                        ForEach(Array(bands.enumerated()), id: \.element.id) { idx, b in
                            let sel = store.selectedBandIndex == idx
                            HStack(spacing: 6) {
                                Toggle("", isOn: Binding(get: { b.enabled }, set: { v in
                                    store.selectedBandIndex = idx
                                    store.mutate { s in if idx < s.bands.count { s.bands[idx].enabled = v } }
                                }))
                                .labelsHidden()
                                .toggleStyle(.checkbox)
                                .frame(width: 24)
                                .accessibilityLabel("Enable band \(idx + 1)")

                                Text("\(idx + 1)")
                                    .font(.system(size: 12).monospacedDigit())
                                    .foregroundStyle(.secondary)
                                    .frame(width: 24, alignment: .leading)

                                Group {
                                    if b.role != .none {
                                        Text("\(b.kind.shortLabel) (\(b.role == .mid ? "mids" : b.role.rawValue))")
                                            .font(.system(size: 12))
                                            .lineLimit(1)
                                    } else {
                                        Menu {
                                            ForEach(FilterType.common + FilterType.advanced, id: \.self) { t in
                                                Button(t.shortLabel) {
                                                    store.selectedBandIndex = idx
                                                    store.mutate { s in if idx < s.bands.count { s.bands[idx].setKind(t) } }
                                                }
                                            }
                                        } label: {
                                            HStack {
                                                Text(b.kind.shortLabel).lineLimit(1)
                                                Spacer()
                                                Image(systemName: "chevron.up.chevron.down").font(.system(size: 9)).foregroundStyle(.secondary)
                                            }
                                            .font(.system(size: 12))
                                        }
                                        .menuStyle(.borderlessButton)
                                    }
                                }
                                .frame(minWidth: 100, maxWidth: .infinity, alignment: .leading)

                                NativeEditableValue(
                                    displayText: "\(Int(b.freq.rounded())) Hz",
                                    editInitialText: String(Int(b.freq.rounded())),
                                    color: .primary,
                                    width: 84,
                                    onCommitNumber: { v in store.mutate { s in if idx < s.bands.count { s.bands[idx].freq = v.clamped(to: 20...20000) } } },
                                    onReset: { store.mutate { s in if idx < s.bands.count { s.bands[idx].freq = 1000 } } }
                                )

                                if b.kind.hasGain {
                                    NativeEditableValue(
                                        displayText: NormalFormat.db(b.gain_db),
                                        editInitialText: String(format: "%.1f", b.gain_db),
                                        color: .primary,
                                        width: 72,
                                        onCommitNumber: { v in store.mutate { s in if idx < s.bands.count { s.bands[idx].gain_db = v.clamped(to: -ui.dbRange...ui.dbRange) } } },
                                        onReset: { store.mutate { s in if idx < s.bands.count { s.bands[idx].gain_db = 0 } } }
                                    )
                                } else {
                                    Text("-").font(.system(size: 12)).foregroundStyle(.secondary).frame(width: 72, alignment: .trailing)
                                }

                                NativeEditableValue(
                                    displayText: String(format: "%.2f", b.q),
                                    editInitialText: String(format: "%.2f", b.q),
                                    color: .primary,
                                    width: 58,
                                    onCommitNumber: { v in store.mutate { s in if idx < s.bands.count { s.bands[idx].q = v.clamped(to: 0.1...18) } } },
                                    onReset: { store.mutate { s in if idx < s.bands.count { s.bands[idx].q = 0.71 } } }
                                )

                                Menu {
                                    ForEach(ChannelMode.allCases, id: \.self) { ch in
                                        Button(ch.label) {
                                            store.selectedBandIndex = idx
                                            store.mutate { s in if idx < s.bands.count { s.bands[idx].channel = ch } }
                                        }
                                    }
                                } label: {
                                    HStack {
                                        Text(b.channel == .Stereo ? "Both" : b.channel.rawValue).lineLimit(1)
                                        Spacer()
                                        Image(systemName: "chevron.up.chevron.down").font(.system(size: 9)).foregroundStyle(.secondary)
                                    }
                                    .font(.system(size: 12))
                                }
                                .menuStyle(.borderlessButton)
                                .frame(width: 90, alignment: .leading)
                            }
                            .padding(.horizontal, 12)
                            .frame(height: 34)
                            .background(sel ? NativeColors.selectedBg(for: colorScheme) : Color.clear)
                            .clipShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
                            .contentShape(Rectangle())
                            .opacity(b.enabled ? 1 : 0.45)
                            .onTapGesture { store.selectedBandIndex = idx }
                        }
                    }

                    NativeRowDivider()
                    HStack(spacing: 4) {
                        Button {
                            store.addBand(BandParams(kind: .Peak, freq: 1000, gain_db: 0, q: 1.4))
                        } label: {
                            Image(systemName: "plus").frame(width: 24, height: 22)
                        }
                        .buttonStyle(.borderless)
                        .help("Add band")
                        .accessibilityLabel("Add band")

                        Button {
                            if let idx = store.selectedBandIndex, idx < store.settings.bands.count, store.settings.bands[idx].role == .none {
                                store.removeBand(at: idx)
                            }
                        } label: {
                            Image(systemName: "minus").frame(width: 24, height: 22)
                        }
                        .buttonStyle(.borderless)
                        .disabled(store.selectedBandIndex == nil)
                        .help("Remove selected band")
                        .accessibilityLabel("Remove selected band")

                        if let solo = store.settings.solo_band {
                            Text("Band \(solo + 1) is soloed.")
                                .font(.system(size: 11)).foregroundStyle(.secondary)
                                .padding(.leading, 8)
                        }
                        Spacer()
                    }
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                }
            }
        }
    }

    private func editorHeader<Extra: View>(_ title: String, @ViewBuilder extra: () -> Extra = { EmptyView() }) -> some View {
        HStack(spacing: 8) {
            Text(title).font(.system(size: 13, weight: .semibold))
            Spacer()
            extra()
            Button("Reset \(store.eqType.label)") {
                store.resetActiveEq()
                ui.showHud("\(store.eqType.label) reset", icon: "arrow.counterclockwise")
            }
            .buttonStyle(.borderless)
            .font(.system(size: 12))

            if mode != .parametric {
                Button("Copy to Parametric") {
                    store.copyToParametric()
                }
                .controlSize(.small)
            }
        }
        .padding(.horizontal, 10)
        .padding(.top, 16)
        .padding(.bottom, 6)
    }

    // MARK: - Live Output Bar (always visible)

    private var liveOutputBar: some View {
        let eqOff = store.settings.eq_bypass
        let clipped = store.clipL || store.clipR
        return VStack(spacing: 0) {
            Divider()
            HStack(spacing: 16) {
                // Preamp
                HStack(spacing: 6) {
                    Text("Preamp")
                        .font(.system(size: 12))
                        .foregroundStyle(eqOff ? .secondary : .primary)
                    Toggle("Auto", isOn: Binding(get: { store.settings.auto_preamp }, set: { v in
                        store.mutate { $0.auto_preamp = v }
                    }))
                    .toggleStyle(.checkbox)
                    .controlSize(.small)
                    .disabled(eqOff)
                    NativeEditableValue(
                        displayText: eqOff ? "Off" : String(format: "%.1f dB", store.displayedPreampDb),
                        editInitialText: String(format: "%.1f", store.displayedPreampDb),
                        color: (eqOff || store.settings.auto_preamp) ? .secondary : .primary,
                        width: 66,
                        disabled: eqOff,
                        onCommitNumber: { v in store.mutate { $0.auto_preamp = false; $0.preamp_db = v.clamped(to: -24...24) } },
                        onReset: { store.mutate { $0.auto_preamp = true; $0.preamp_db = 0 } }
                    )
                }

                Divider().frame(height: 18)

                // L/R Level + Clip
                HStack(spacing: 8) {
                    VStack(spacing: 4) {
                        nativeLevelBar("L", db: store.peakOutL)
                        nativeLevelBar("R", db: store.peakOutR)
                    }
                    .frame(width: 150)

                    Button { store.clearClip() } label: {
                        Text("Clip")
                            .font(.system(size: 10, weight: .semibold))
                            .foregroundStyle(clipped ? Color.black.opacity(0.86) : Color.secondary)
                            .padding(.horizontal, 8)
                            .frame(height: 20)
                            .background(clipped ? NativeColors.amberFill : NativeColors.fillBg(for: colorScheme))
                            .clipShape(Capsule())
                    }
                    .buttonStyle(.plain)
                    .help(clipped ? "Output clipped. Click to reset." : "Clip indicator")
                    .accessibilityLabel("Clip indicator")
                    .accessibilityValue(clipped ? "Clipped" : "Clear")
                }

                Spacer(minLength: 8)

                // Master volume
                HStack(spacing: 8) {
                    Image(systemName: store.masterVolumeDb <= -59.5 ? "speaker.slash" : "speaker.wave.2")
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                    Slider(value: Binding(
                        get: { store.masterVolumeDb },
                        set: { store.setMasterVolume(db: $0) }
                    ), in: -60...6, step: 0.5)
                    .frame(width: 120)
                    .help(store.hwVolume ? "Hardware volume active (software trim)" : "Master volume (⌃⌥⌘↑/↓)")
                    .accessibilityLabel("Master volume")
                    .accessibilityValue(store.masterVolumeDb <= -59.5 ? "Muted" : String(format: "%+.1f dB", store.masterVolumeDb))
                    NativeEditableValue(
                        displayText: store.masterVolumeDb <= -59.5 ? "Mute" : String(format: "%+.1f dB", store.masterVolumeDb),
                        editInitialText: String(format: "%.1f", store.masterVolumeDb),
                        width: 64,
                        onCommitNumber: { v in store.setMasterVolume(db: v.clamped(to: -60...6)) },
                        onReset: { store.setMasterVolume(db: 0) }
                    )
                }
            }
            .padding(.horizontal, 18)
            .padding(.vertical, 8)
            .background(.regularMaterial)
        }
    }

    // MARK: - Output Card

    private var outputCard: some View {
        NativeCard {
            NativeRow {
                Text("Balance")
                Spacer()
                HStack(spacing: 8) {
                    Text("L").font(.system(size: 11)).foregroundStyle(.secondary)
                    Slider(value: Binding(get: { store.settings.balance }, set: { v in
                        store.mutate { $0.balance = abs(v) < 0.02 ? 0 : (v * 50).rounded() / 50 }
                    }), in: -1...1)
                    .tint(NativeColors.accent())
                    .frame(width: 210)
                    .accessibilityLabel("Balance")
                    .accessibilityValue(NormalFormat.balance(store.settings.balance))
                    Text("R").font(.system(size: 11)).foregroundStyle(.secondary)
                }
                NativeEditableValue(
                    displayText: NormalFormat.balance(store.settings.balance),
                    editInitialText: "\(Int((store.settings.balance * 100).rounded()))",
                    width: 72,
                    onCommitNumber: { v in store.mutate { $0.balance = (v / 100).clamped(to: -1...1) } },
                    onReset: { store.mutate { $0.balance = 0 } }
                )
            }
            NativeRowDivider()

            NativeRow {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Limiter ceiling")
                    if let l = store.loudness, l.momentary_lufs > -110 {
                        Button {
                            store.resetLoudness()
                            ui.showHud("Integrated LUFS reset")
                        } label: {
                            Text(String(format: "Loudness: M %.1f  I %.1f LUFS  TP %.1f dBTP", l.momentary_lufs, l.integrated_lufs, max(l.true_peak_l_dbtp, l.true_peak_r_dbtp)))
                                .font(.system(size: 11).monospacedDigit())
                                .foregroundStyle(.secondary)
                        }
                        .buttonStyle(.plain)
                        .help("Click to reset integrated LUFS")
                        .accessibilityLabel("Reset integrated LUFS")
                    }
                }
                Spacer()
                Slider(value: Binding(
                    get: { store.settings.limiter_ceiling_db },
                    set: { v in store.mutate({ $0.limiter_ceiling_db = ((v * 10).rounded() / 10).clamped(to: -12...6) }, recordUndo: false) }
                ), in: -12...6)
                .tint(NativeColors.accent())
                .frame(width: 210)
                .accessibilityLabel("Limiter ceiling")
                .accessibilityValue(String(format: "%.1f dB", store.settings.limiter_ceiling_db))
                NativeEditableValue(
                    displayText: String(format: "%.1f dB", store.settings.limiter_ceiling_db),
                    editInitialText: String(format: "%.1f", store.settings.limiter_ceiling_db),
                    width: 72,
                    onCommitNumber: { v in store.mutate { $0.limiter_ceiling_db = v.clamped(to: -12...6) } },
                    onReset: { store.mutate { $0.limiter_ceiling_db = -0.3 } }
                )
            }
            NativeRowDivider()

            NativeRow {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Headphone correction")
                    Text(store.settings.correction.map { "\($0.name)\($0.enabled ? "" : ", off")" } ?? "None for \(store.currentOutputName)")
                        .font(.system(size: 11)).foregroundStyle(.secondary)
                }
                Spacer()
                Button(store.settings.correction != nil ? "Adjust…" : "Find…") {
                    NotificationCenter.default.post(name: .eqxSelectPage, object: Page.headphones)
                }
                .buttonStyle(.borderless)
                if let c = store.settings.correction {
                    Toggle("", isOn: Binding(get: { c.enabled }, set: { store.setCorrectionEnabled($0) }))
                        .labelsHidden()
                        .toggleStyle(.switch)
                        .controlSize(.mini)
                        .accessibilityLabel("Headphone correction")
                }
            }
        }
    }

    private func nativeLevelBar(_ label: String, db: Double) -> some View {
        let frac = min(max((db + 60.0) / 60.0, 0), 1)
        return HStack(spacing: 8) {
            Text(label).font(.system(size: 11)).foregroundStyle(.secondary).frame(width: 12)
            GeometryReader { g in
                ZStack(alignment: .leading) {
                    Capsule().fill(NativeColors.fillBg(for: colorScheme))
                    Capsule()
                        .fill(LinearGradient(stops: [
                            .init(color: .green, location: 0),
                            .init(color: .green, location: 0.72),
                            .init(color: .yellow, location: 0.72),
                            .init(color: .yellow, location: 0.88),
                            .init(color: NativeColors.amberFill, location: 0.88),
                            .init(color: NativeColors.amberFill, location: 1),
                        ], startPoint: .leading, endPoint: .trailing))
                        .mask(HStack(spacing: 0) {
                            Rectangle().frame(width: g.size.width * frac)
                            Spacer(minLength: 0)
                        })
                }
            }
            .frame(height: 6)
        }
    }

    // MARK: - Effects Summary Card

    private var effectsSummaryCard: some View {
        let inChain = Set(store.settings.effects.map(\.kind))
        let addable = EffectKind.builtins.filter { !inChain.contains($0) }
        return NativeCard {
            NativeRow {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 16) {
                        if store.settings.effects.isEmpty {
                            Text("No effects active")
                                .font(.system(size: 12))
                                .foregroundStyle(.secondary)
                        } else {
                            ForEach(Array(store.settings.effects.enumerated()), id: \.offset) { i, fx in
                                HStack(spacing: 6) {
                                    Toggle("", isOn: Binding(get: { fx.isEnabled }, set: { store.setEffectEnabled(at: i, on: $0) }))
                                        .labelsHidden()
                                        .toggleStyle(.switch)
                                        .controlSize(.mini)
                                        .accessibilityLabel("\(fx.title) enabled")
                                    Button(fx.title) {
                                        NotificationCenter.default.post(name: .eqxSelectPage, object: Page.effects)
                                    }
                                    .buttonStyle(.plain)
                                    .font(.system(size: 12))
                                }
                            }
                        }
                    }
                }
                Menu("Add Effect") {
                    ForEach(addable) { kind in
                        Button(kind.title) { store.setEffect(kind, on: true) }
                    }
                }
                .fixedSize()
                .disabled(addable.isEmpty)
            }
        }
    }
}

// MARK: - Native EQ Graph

struct NativeEqGraphView: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NativeUiState
    @Environment(\.colorScheme) private var colorScheme
    @AppStorage("teShowGrid") private var showGrid = true
    @State private var dragIdx: Int? = nil
    @State private var hoveredIdx: Int? = nil

    private let gutterL: CGFloat = 36
    private let gutterR: CGFloat = 12
    private let gutterT: CGFloat = 28
    private let gutterB: CGFloat = 22
    private let freqs: [Double] = [20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000]

    private func xOf(_ f: Double, _ w: CGFloat) -> CGFloat {
        gutterL + CGFloat(log10(max(20, f) / 20.0) / 3.0) * (w - gutterL - gutterR)
    }

    private func fOf(_ x: CGFloat, _ w: CGFloat) -> Double {
        let t = min(max(Double((x - gutterL) / max(w - gutterL - gutterR, 1)), 0), 1)
        return 20.0 * pow(1000.0, t)
    }

    private func yOf(_ g: Double, _ h: CGFloat) -> CGFloat {
        gutterT + (1.0 - CGFloat((g + ui.dbRange) / (2.0 * ui.dbRange))) * (h - gutterT - gutterB)
    }

    private func gOf(_ y: CGFloat, _ h: CGFloat) -> Double {
        ui.dbRange - Double((y - gutterT) / max(h - gutterT - gutterB, 1)) * 2.0 * ui.dbRange
    }

    private func curveBands() -> [BandParams] {
        let bands = store.settings.bands
        if store.eqType.graphicCount != nil,
           store.settings.graphic_compensation,
           store.graphicCompensated,
           store.graphicGains.count == bands.count {
            return zip(bands, store.graphicGains).map { b, g in
                var copy = b; copy.gain_db = g; return copy
            }
        }
        if let solo = store.settings.solo_band, solo < bands.count {
            return [bands[solo]]
        }
        return bands.filter(\.enabled)
    }

    var body: some View {
        GeometryReader { geo in
            let w = geo.size.width
            let h = geo.size.height
            let dim = store.holdBypass || store.settings.bypass || store.deviceBypass
            let interactive = store.eqType != .graphic10 && store.eqType != .graphic15 && store.eqType != .graphic31
            let accent = NativeColors.accent()

            ZStack(alignment: .topLeading) {
                Canvas { ctx, size in
                    draw(ctx: ctx, w: size.width, h: size.height, dim: dim, accent: accent)
                }
                .opacity(store.deviceBypass ? 0.35 : 1)
                .contentShape(Rectangle())
                .gesture(
                    SpatialTapGesture(count: 2).onEnded { v in
                        guard store.eqType == .parametric else { return }
                        let f = fOf(v.location.x, w).clamped(to: 20...20000)
                        let g = ((gOf(v.location.y, h) * 2).rounded() / 2).clamped(to: -ui.dbRange...ui.dbRange)
                        store.addBand(BandParams(kind: .Peak, freq: f, gain_db: g, q: 1.4))
                    }
                )

                // Draggable nodes
                let bands = store.settings.bands
                ForEach(Array(bands.enumerated()), id: \.element.id) { idx, b in
                    let nx = xOf(b.freq, w)
                    let ny = yOf(b.kind.hasGain ? b.gain_db.clamped(to: -ui.dbRange...ui.dbRange) : 0, h)
                    let isSel = store.eqType == .parametric && store.selectedBandIndex == idx
                    let isHot = dragIdx == idx || hoveredIdx == idx
                    let radius: CGFloat = store.eqType.graphicCount != nil ? 3 : (isSel || isHot ? 7 : 5.5)

                    ZStack {
                        if isSel {
                            Circle()
                                .stroke(accent.opacity(0.35), lineWidth: 3)
                                .frame(width: 22, height: 22)
                        }
                        Circle()
                            .fill(b.enabled && !store.settings.eq_bypass ? accent : Color.gray)
                            .frame(width: radius * 2, height: radius * 2)
                            .overlay(Circle().stroke(colorScheme == .dark ? Color(hex: 0x1E1E20) : Color.white, lineWidth: 2))
                        if store.eqType == .parametric {
                            Text("\(idx + 1)")
                                .font(.system(size: 9, weight: .semibold))
                                .foregroundStyle(.secondary)
                                .offset(y: -(isSel ? 17 : 13))
                        }
                    }
                    .frame(width: 28, height: 28)
                    .contentShape(Circle())
                    .onHover { inside in
                        hoveredIdx = inside ? idx : (hoveredIdx == idx ? nil : hoveredIdx)
                        if inside { NSCursor.pointingHand.push() } else { NSCursor.pop() }
                    }
                    .onScrollWheel { dy in
                        guard store.eqType == .parametric else { return }
                        store.selectedBandIndex = idx
                        store.mutate { s in
                            guard idx < s.bands.count else { return }
                            let factor = pow(1.06, dy)
                            s.bands[idx].q = (s.bands[idx].q * factor).clamped(to: 0.1...18)
                        }
                    }
                    .position(x: nx, y: ny)
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(b.role == .none ? "Band \(idx + 1)" : b.role.rawValue.capitalized)
                    .accessibilityValue(b.kind.hasGain ? "\(NormalFormat.hz(b.freq)), \(NormalFormat.db(b.gain_db))" : NormalFormat.hz(b.freq))
                    .accessibilityAdjustableAction { dir in
                        guard b.kind.hasGain else { return }
                        let step = dir == .increment ? 0.5 : -0.5
                        store.selectedBandIndex = idx
                        store.mutate { s in
                            if idx < s.bands.count {
                                s.bands[idx].gain_db = (s.bands[idx].gain_db + step).clamped(to: -ui.dbRange...ui.dbRange)
                            }
                        }
                    }
                    .gesture(
                        DragGesture(minimumDistance: 0, coordinateSpace: .named("nativePlot"))
                            .onChanged { v in
                                if dragIdx != idx {
                                    dragIdx = idx
                                    store.selectedBandIndex = idx
                                    store.beginUndoGroup()
                                }
                                if store.eqType.graphicCount != nil && abs(v.translation.width) > 16 {
                                    ui.showLockHint()
                                }
                                let g = ((gOf(v.location.y, h) * 2).rounded() / 2).clamped(to: -ui.dbRange...ui.dbRange)
                                store.mutate({ s in
                                    guard idx < s.bands.count else { return }
                                    if interactive && store.eqType == .parametric {
                                        s.bands[idx].freq = fOf(v.location.x, w).clamped(to: 20...20000)
                                    }
                                    if s.bands[idx].kind.hasGain {
                                        s.bands[idx].gain_db = g
                                    }
                                }, recordUndo: false)
                            }
                            .onEnded { _ in dragIdx = nil }
                    )
                    .simultaneousGesture(
                        TapGesture(count: 2).onEnded {
                            store.selectedBandIndex = idx
                            store.mutate { s in
                                if idx < s.bands.count, s.bands[idx].kind.hasGain { s.bands[idx].gain_db = 0 }
                            }
                        }
                    )
                    .contextMenu {
                        Button(b.enabled ? "Disable Band" : "Enable Band") {
                            store.mutate { s in if idx < s.bands.count { s.bands[idx].enabled.toggle() } }
                        }
                        Button(store.settings.solo_band == idx ? "Unsolo Band" : "Solo Band") {
                            store.mutate { s in s.solo_band = (s.solo_band == idx) ? nil : idx }
                        }
                        if b.role == .none && store.eqType == .parametric {
                            Menu("Filter Type") {
                                ForEach(FilterType.common + FilterType.advanced, id: \.self) { t in
                                    Button(t.shortLabel) {
                                        store.mutate { s in if idx < s.bands.count { s.bands[idx].setKind(t) } }
                                    }
                                }
                            }
                        }
                        if b.kind.hasGain {
                            Button("Reset Gain to 0 dB") {
                                store.mutate { s in if idx < s.bands.count { s.bands[idx].gain_db = 0 } }
                            }
                        }
                        if b.role == .none && store.eqType == .parametric {
                            Divider()
                            Button("Delete Band", role: .destructive) {
                                store.removeBand(at: idx)
                            }
                        }
                    }
                }

                // Floating readout for hovered/dragged band
                if let activeIdx = dragIdx ?? hoveredIdx, activeIdx < bands.count {
                    let b = bands[activeIdx]
                    let nx = xOf(b.freq, w)
                    let ny = yOf(b.kind.hasGain ? b.gain_db.clamped(to: -ui.dbRange...ui.dbRange) : 0, h)
                    let readout = b.kind.hasGain
                        ? "\(NormalFormat.hz(b.freq))  \(NormalFormat.db(b.gain_db))  Q \(String(format: "%.2f", b.q))"
                        : "\(NormalFormat.hz(b.freq))  Q \(String(format: "%.2f", b.q))"
                    Text(readout)
                        .font(.system(size: 11).monospacedDigit())
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 6, style: .continuous))
                        .overlay(RoundedRectangle(cornerRadius: 6, style: .continuous).strokeBorder(NativeColors.separator(for: colorScheme), lineWidth: 0.5))
                        .position(x: nx.clamped(to: 90...max(90, w - 90)), y: max(18, ny - 26))
                        .allowsHitTesting(false)
                }

                // Legend top-left
                HStack(spacing: 14) {
                    HStack(spacing: 5) {
                        Rectangle().fill(accent).frame(width: 14, height: 2)
                        Text(store.eqType.label)
                    }
                    if let c = store.settings.activeCorrection, c.enabled {
                        HStack(spacing: 5) {
                            Rectangle().stroke(style: StrokeStyle(lineWidth: 1.5, dash: [4, 3]))
                                .foregroundStyle(.secondary).frame(width: 14, height: 2)
                            Text("Correction")
                        }
                    }
                }
                .font(.system(size: 11))
                .foregroundStyle(.secondary)
                .padding(.leading, 44)
                .padding(.top, 8)
                .allowsHitTesting(false)

                if store.holdBypass {
                    HStack(spacing: 6) {
                        Image(systemName: "ear")
                        Text("Hearing the original")
                    }
                    .font(.system(size: 11, weight: .semibold))
                    .padding(.horizontal, 10)
                    .frame(height: 22)
                    .background(.regularMaterial, in: Capsule())
                    .position(x: w / 2, y: 18)
                }

                if store.deviceBypass {
                    HStack(spacing: 14) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text("eqx is off for \(store.currentOutputName)").font(.system(size: 13, weight: .semibold))
                            Text("This output plays unprocessed. Your EQ and effects are kept.").font(.system(size: 12)).foregroundStyle(.secondary)
                        }
                        Button("Process This Output") {
                            let uid = store.currentOutputUid
                            if !uid.isEmpty { store.setDeviceOff(uid: uid, off: false) }
                        }
                    }
                    .padding(12)
                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
                    .position(x: w / 2, y: h / 2)
                }
            }
            .coordinateSpace(name: "nativePlot")
        }
    }

    private func spectrumTracePath(_ bins: [Float], w: CGFloat, h: CGFloat) -> Path {
        var sp = Path()
        for (i, v) in bins.enumerated() {
            let x = gutterL + CGFloat(i) / CGFloat(max(bins.count - 1, 1)) * (w - gutterL - gutterR)
            let y = min(max(gutterT + (1 - CGFloat((Double(v) + 84) / 84)) * (h - gutterT - gutterB), gutterT), h - gutterB)
            let pt = CGPoint(x: x, y: y)
            if i == 0 { sp.move(to: pt) } else { sp.addLine(to: pt) }
        }
        return sp
    }

    private func draw(ctx: GraphicsContext, w: CGFloat, h: CGFloat, dim: Bool, accent: Color) {
        let step = ui.dbRange / 2.0
        for d in stride(from: -ui.dbRange, through: ui.dbRange + 0.01, by: step) {
            let y = yOf(d, h).rounded() + 0.5
            let isZero = abs(d) < 0.001
            if showGrid || isZero {
                var p = Path()
                p.move(to: CGPoint(x: gutterL, y: y)); p.addLine(to: CGPoint(x: w - gutterR, y: y))
                ctx.stroke(p, with: .color(isZero ? Color.secondary.opacity(0.35) : NativeColors.separator(for: colorScheme)), lineWidth: 1)
            }
            let lbl = "\(d > 0 ? "+" : (d < 0 ? "−" : ""))\(Int(abs(d)))"
            ctx.draw(Text(lbl).font(.system(size: 10)).foregroundStyle(.secondary), at: CGPoint(x: gutterL - 14, y: y))
        }
        for f in freqs {
            let x = xOf(f, w).rounded() + 0.5
            if showGrid {
                var p = Path()
                p.move(to: CGPoint(x: x, y: gutterT)); p.addLine(to: CGPoint(x: x, y: h - gutterB))
                ctx.stroke(p, with: .color(NativeColors.separator(for: colorScheme)), lineWidth: 1)
            }
            if f > 20 && f < 20000 {
                ctx.draw(Text(NormalFormat.hzShort(f)).font(.system(size: 10)).foregroundStyle(.secondary), at: CGPoint(x: x, y: h - gutterB / 2))
            }
        }

        // Spectrum fill
        if !store.spectrumPeaks.isEmpty && !dim {
            let spec = store.spectrumPeaks
            var sp = Path()
            sp.move(to: CGPoint(x: gutterL, y: h - gutterB))
            for (i, v) in spec.enumerated() {
                let x = gutterL + CGFloat(i) / CGFloat(max(spec.count - 1, 1)) * (w - gutterL - gutterR)
                let y = gutterT + (1 - CGFloat((Double(v) + 84) / 84)) * (h - gutterT - gutterB)
                sp.addLine(to: CGPoint(x: x, y: min(max(y, gutterT), h - gutterB)))
            }
            sp.addLine(to: CGPoint(x: w - gutterR, y: h - gutterB))
            sp.closeSubpath()
            ctx.fill(sp, with: .color(Color.primary.opacity(colorScheme == .dark ? 0.08 : 0.06)))
        }

        // Pre-EQ spectrum trace (dashed) & peak-hold trace
        if !dim {
            if let pre = store.status?.spectrum_pre, !pre.isEmpty {
                ctx.stroke(
                    spectrumTracePath(pre, w: w, h: h),
                    with: .color(Color.secondary.opacity(colorScheme == .dark ? 0.45 : 0.5)),
                    style: StrokeStyle(lineWidth: 1, dash: [3, 3])
                )
            }
            if !store.spectrumPeakHold.isEmpty {
                ctx.stroke(
                    spectrumTracePath(store.spectrumPeakHold, w: w, h: h),
                    with: .color(Color.primary.opacity(colorScheme == .dark ? 0.4 : 0.35)),
                    lineWidth: 1
                )
            }
        }

        // Dashed correction curve
        if let corr = store.settings.activeCorrection {
            var cp = Path()
            let eff = corr.effectiveBands
            for px in stride(from: gutterL, through: w - gutterR, by: 2) {
                let f = fOf(px, w)
                let db = eff.filter(\.enabled).reduce(0.0) { $0 + BiquadEval.magnitudeDb(band: $1, freq: f, sampleRate: store.sampleRate) }
                let y = yOf(db.clamped(to: -ui.dbRange * 1.1...ui.dbRange * 1.1), h)
                if px == gutterL { cp.move(to: CGPoint(x: px, y: y)) } else { cp.addLine(to: CGPoint(x: px, y: y)) }
            }
            ctx.stroke(cp, with: .color(.secondary), style: StrokeStyle(lineWidth: 1.5, dash: [4, 3]))
        }

        // Main EQ curve
        let eqBypassed = dim || store.settings.eq_bypass
        let bands = store.settings.eq_bypass ? [] : curveBands()
        var line = Path()
        var fill = Path()
        fill.move(to: CGPoint(x: gutterL, y: yOf(0, h)))
        for px in stride(from: gutterL, through: w - gutterR + 0.1, by: 2) {
            let f = fOf(px, w)
            let db = bands.reduce(0.0) { $0 + BiquadEval.magnitudeDb(band: $1, freq: f, sampleRate: store.sampleRate) }
            let pt = CGPoint(x: px, y: yOf(db.clamped(to: -ui.dbRange * 1.1...ui.dbRange * 1.1), h))
            if px == gutterL { line.move(to: pt) } else { line.addLine(to: pt) }
            fill.addLine(to: pt)
        }
        fill.addLine(to: CGPoint(x: w - gutterR, y: yOf(0, h)))
        fill.closeSubpath()

        ctx.fill(fill, with: .color(accent.opacity(eqBypassed ? 0.04 : 0.13)))
        ctx.stroke(line, with: .color(eqBypassed ? accent.opacity(0.35) : accent),
                   style: StrokeStyle(lineWidth: 2, lineJoin: .round, dash: eqBypassed ? [5, 4] : []))
    }
}

// MARK: - Native Graphic Sliders (with #A84300 light / #FFB340 dark amber readout)

private struct NativeGraphicSliders: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NativeUiState
    @Environment(\.colorScheme) private var colorScheme
    @State private var hovered: Int? = nil

    var body: some View {
        let bands = store.settings.bands
        let dense = bands.count > 15
        let showActual = !store.settings.graphic_compensation

        HStack(spacing: dense ? 2 : 6) {
            ForEach(Array(bands.enumerated()), id: \.element.id) { idx, b in
                let actualCurve: Double = showActual
                    ? bands.filter(\.enabled).reduce(0.0) { $0 + BiquadEval.magnitudeDb(band: $1, freq: b.freq, sampleRate: store.sampleRate) }
                    : b.gain_db
                let delta = actualCurve - b.gain_db
                let showDelta = showActual && abs(delta) >= 0.5
                let isHover = hovered == idx

                VStack(spacing: 4) {
                    Text(NormalFormat.db(b.gain_db, unit: false))
                        .font(.system(size: dense ? 9.5 : 11).monospacedDigit())
                        .foregroundStyle(.secondary)
                        .frame(height: 14)
                        .opacity(!dense || isHover ? 1 : 0)

                    GeometryReader { geo in
                        let h = geo.size.height
                        let t = CGFloat((12.0 - b.gain_db) / 24.0)
                        let yThumb = 8 + t * (h - 16)
                        let yZero = h / 2.0
                        ZStack(alignment: .top) {
                            Capsule().fill(NativeColors.fillBg(for: colorScheme)).frame(width: 4)
                            Rectangle().fill(Color.secondary.opacity(0.35)).frame(width: 12, height: 1).offset(y: yZero)
                            Rectangle()
                                .fill(NativeColors.accent())
                                .frame(width: 4, height: abs(yThumb - yZero))
                                .offset(y: min(yZero, yThumb))
                            RoundedRectangle(cornerRadius: 4, style: .continuous)
                                .fill(Color(nsColor: .controlColor))
                                .frame(width: dense ? 14 : 18, height: 14)
                                .overlay(
                                    RoundedRectangle(cornerRadius: 4, style: .continuous)
                                        .strokeBorder(NativeColors.separator(for: colorScheme), lineWidth: 0.5)
                                )
                                .overlay(
                                    Rectangle()
                                        .fill(Color.secondary.opacity(0.5))
                                        .frame(width: dense ? 8 : 10, height: 1)
                                )
                                .shadow(color: .black.opacity(colorScheme == .dark ? 0.35 : 0.12), radius: 1.5, y: 1)
                                .offset(y: yThumb - 7)
                        }
                        .frame(maxWidth: .infinity)
                        .contentShape(Rectangle())
                        .gesture(
                            DragGesture(minimumDistance: 0)
                                .onChanged { v in
                                    if abs(v.translation.width) > 14 { ui.showLockHint() }
                                    let frac = min(max(Double((v.location.y - 8) / max(h - 16, 1)), 0), 1)
                                    let g = ((12.0 - frac * 24.0) * 2).rounded() / 2
                                    store.mutate { s in if idx < s.bands.count { s.bands[idx].gain_db = g.clamped(to: -12...12) } }
                                }
                        )
                        .simultaneousGesture(
                            TapGesture(count: 2).onEnded {
                                store.mutate { s in if idx < s.bands.count { s.bands[idx].gain_db = 0 } }
                            }
                        )
                        .onScrollWheel { dy in
                            let step = dy > 0 ? 0.5 : -0.5
                            store.mutate { s in
                                if idx < s.bands.count {
                                    s.bands[idx].gain_db = (s.bands[idx].gain_db + step).clamped(to: -12...12)
                                }
                            }
                        }
                    }
                    .frame(height: 132)
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel("\(NormalFormat.hzShort(b.freq)) band")
                    .accessibilityValue(NormalFormat.db(b.gain_db))
                    .accessibilityAdjustableAction { dir in
                        let step = dir == .increment ? 0.5 : -0.5
                        store.mutate { s in
                            if idx < s.bands.count {
                                s.bands[idx].gain_db = (s.bands[idx].gain_db + step).clamped(to: -12...12)
                            }
                        }
                    }

                    Text(NormalFormat.hzShort(b.freq))
                        .font(.system(size: dense ? 8.5 : 11))
                        .foregroundStyle(dense && idx % 2 != 0 && !isHover ? .secondary : .primary)
                        .lineLimit(1)
                        .minimumScaleFactor(0.75)

                    if showActual {
                        Text(showDelta ? "actual \(NormalFormat.db(actualCurve, unit: false))" : "")
                            .font(.system(size: 9.5, weight: delta > 3 ? .semibold : .regular).monospacedDigit())
                            .foregroundStyle(delta > 3 ? NativeColors.amberText(for: colorScheme) : .secondary)
                            .lineLimit(1)
                            .minimumScaleFactor(0.65)
                            .frame(height: 14)
                            .opacity(!dense || isHover ? 1 : 0)
                    }
                }
                .frame(maxWidth: .infinity)
                .onHover { inside in hovered = inside ? idx : (hovered == idx ? nil : hovered) }
            }
        }
        .padding(.horizontal, dense ? 10 : 18)
        .padding(.vertical, 10)
    }
}

private struct NativeEqTypePickerPopover: View {
    @Bindable var store: EqxStore
    @Binding var isPresented: Bool
    @Environment(\.colorScheme) private var colorScheme
    @State private var highlightedIndex: Int = 0
    @State private var keyMonitor: Any? = nil

    private let types = EqType.pickerOrder

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            ForEach(Array(types.enumerated()), id: \.offset) { idx, t in
                let selected = t == store.eqType
                let highlighted = highlightedIndex == idx
                let flat = store.isEqTypeFlat(t)
                Button {
                    select(t)
                } label: {
                    HStack(spacing: 8) {
                        Image(systemName: "checkmark")
                            .font(.system(size: 11, weight: .semibold))
                            .foregroundStyle(.primary)
                            .opacity(selected ? 1 : 0)
                            .frame(width: 14, alignment: .center)

                        Text(t.label)
                            .font(.system(size: 13, weight: selected ? .semibold : .regular))
                            .foregroundStyle(.primary)
                            .frame(width: 82, alignment: .leading)

                        Text(t.pickerDescription)
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                            .lineLimit(1)

                        Spacer(minLength: 10)

                        if flat {
                            Text("flat")
                                .font(.system(size: 11))
                                .foregroundStyle(.secondary)
                        }
                    }
                    .padding(.horizontal, 10)
                    .frame(height: 28)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(
                        highlighted ? NativeColors.fillBg(for: colorScheme) : Color.clear,
                        in: RoundedRectangle(cornerRadius: 6, style: .continuous)
                    )
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .onHover { inside in
                    if inside { highlightedIndex = idx }
                }
            }

            Divider()
                .padding(.vertical, 4)

            Text("Each type keeps its own settings. Only the selected one plays.")
                .font(.system(size: 11))
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.leading, 32)
                .padding(.trailing, 10)
                .padding(.bottom, 4)
        }
        .padding(8)
        .frame(width: 310)
        .onAppear {
            highlightedIndex = types.firstIndex(of: store.eqType) ?? 0
            keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { ev in
                switch ev.keyCode {
                case 125: // Down
                    highlightedIndex = min(types.count - 1, highlightedIndex + 1)
                    return nil
                case 126: // Up
                    highlightedIndex = max(0, highlightedIndex - 1)
                    return nil
                case 36, 76, 49: // Return / Enter / Space
                    select(types[highlightedIndex])
                    return nil
                case 53: // Esc
                    isPresented = false
                    return nil
                default:
                    return ev
                }
            }
        }
        .onDisappear {
            if let m = keyMonitor { NSEvent.removeMonitor(m); keyMonitor = nil }
        }
    }

    private func select(_ t: EqType) {
        isPresented = false
        store.setEqType(t)
    }
}
