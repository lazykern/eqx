import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct NormalHeadphonesPage: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NormalUiState
    var narrow: Bool
    var wide: Bool

    @State private var dropTargeted = false
    @State private var savedFilter = ""
    @State private var onlineQuery = ""
    @State private var onlineSource = "autoeq"
    @State private var searchDebounce: Task<Void, Never>? = nil

    var body: some View {
        let inset: CGFloat = narrow ? 18 : 24
        if ui.hpFindView {
            findView(inset: inset)
        } else {
            mainView(inset: inset)
        }
    }

    // MARK: - Main Headphones & Outputs View

    private func mainView(inset: CGFloat) -> some View {
        VStack(spacing: 0) {
            // Sub-bar (40px)
            HStack(spacing: 14) {
                Text("Headphones").font(NormalFont.body).foregroundStyle(NormalColor.text)
                Text("Each output keeps its own correction. Presets don't change it.")
                    .font(NormalFont.body)
                    .foregroundStyle(NormalColor.mid)
                    .lineLimit(1)
                Spacer()
            }
            .padding(.horizontal, inset)
            .frame(height: 40)
            Rectangle().fill(NormalColor.line).frame(height: 1)

            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    if let sug = store.suggestion, sug.outputUid == store.currentOutputUid, store.settings.correction == nil {
                        suggestionBanner(sug)
                    }

                    topCorrectionArea
                        .frame(minHeight: store.settings.correction != nil ? 250 : 180, alignment: .topLeading)

                    NormalSectionHeader("Outputs")
                        .padding(.top, 4)

                    VStack(spacing: 2) {
                        ForEach(store.outputs) { output in
                            outputRow(output)
                        }
                    }

                    fallbackRow
                }
                .padding(.horizontal, inset)
                .padding(.vertical, 18)
            }
        }
    }

    @ViewBuilder
    private var topCorrectionArea: some View {
        if let corr = store.settings.correction {
            VStack(alignment: .leading, spacing: 12) {
                HStack(alignment: .top, spacing: 12) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("Correction for \(store.currentOutputName)")
                            .font(NormalFont.body)
                            .foregroundStyle(NormalColor.dim)
                        NormalMarquee(text: corr.name, font: NormalFont.big, color: NormalColor.text)
                        Text(corr.source.isEmpty
                             ? "\(corr.bands.count) filters."
                             : "Measured by \(corr.source), \(corr.bands.count) filters.")
                            .font(NormalFont.body)
                            .foregroundStyle(NormalColor.mid)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)

                    HStack(spacing: 8) {
                        NormalButton(
                            title: corr.enabled ? "Correction on" : "Correction off",
                            isOn: corr.enabled,
                            hasLed: true,
                            ledOn: corr.enabled,
                            width: 150
                        ) {
                            store.setCorrectionEnabled(!corr.enabled)
                        }
                        NormalButton(title: "Change") { ui.hpFindView = true }
                        NormalButton(title: "Export…") {
                            store.exportCorrection { text in
                                guard let text else { return }
                                store.presentSavePanel(
                                    defaultName: "\(corr.name).txt",
                                    allowedExtensions: ["txt"],
                                    title: "Export Headphone Correction",
                                    text: text
                                ) { url in
                                    ui.showToast("Exported \(url.lastPathComponent)")
                                }
                            }
                        }
                        NormalButton(title: "Remove") {
                            let outName = store.currentOutputName
                            store.setCorrection(nil)
                            ui.showToast("Correction removed from \(outName)")
                        }
                    }
                }

                miniCorrectionCurve(corr)
                    .frame(height: 148)

                adjustmentRow(corr)
            }
        } else {
            let isBuiltinSpeaker = store.currentOutputName.lowercased().contains("macbook")
                || store.currentOutputName.lowercased().contains("built-in")
            VStack(alignment: .leading, spacing: 8) {
                Text("Correction for \(store.currentOutputName)")
                    .font(NormalFont.body).foregroundStyle(NormalColor.dim)
                Text("No correction")
                    .font(NormalFont.big).foregroundStyle(NormalColor.text)
                Text(isBuiltinSpeaker
                     ? "Built-in speakers don't need a headphone correction. Speaker boost in Effects can help them."
                     : "eqx can't tell which headphones these are. Pick a saved correction or import a ParametricEQ.txt file.")
                    .font(NormalFont.body).foregroundStyle(NormalColor.mid)
                    .frame(maxWidth: 640, alignment: .leading)
                HStack(spacing: 8) {
                    NormalButton(title: "Manage corrections") { ui.hpFindView = true }
                }
                .padding(.top, 6)
            }
        }
    }

    private func miniCorrectionCurve(_ corr: Correction) -> some View {
        let gutterW: CGFloat = 52
        let axisH: CGFloat = 22
        let bands = corr.effectiveBands
        let freqs = [100.0, 1000.0, 10000.0]

        return GeometryReader { geo in
            let pw = max(100, geo.size.width - gutterW - 2)
            let ph = max(60, geo.size.height - axisH)
            let yOf: (Double) -> CGFloat = { g in ph / 2.0 - CGFloat(g / 12.0) * max(1, ph / 2.0 - 6.0) }
            let xOf: (Double) -> CGFloat = { f in CGFloat(log10(max(20, f) / 20.0) / 3.0) * pw }

            ZStack(alignment: .topLeading) {
                ZStack(alignment: .topTrailing) {
                    ForEach([6.0, 0.0, -6.0], id: \.self) { v in
                        Text("\(v > 0 ? "+" : (v < 0 ? "−" : ""))\(Int(abs(v))) dB")
                            .font(NormalFont.body)
                            .foregroundStyle(Color(hex: 0x7E7E85))
                            .position(x: gutterW - 28, y: yOf(v))
                    }
                }
                .frame(width: gutterW, height: ph)

                Canvas { ctx, size in
                    for f in freqs {
                        let x = xOf(f)
                        var p = Path()
                        p.move(to: CGPoint(x: x, y: 0)); p.addLine(to: CGPoint(x: x, y: size.height))
                        ctx.stroke(p, with: .color(NormalColor.grid), lineWidth: 1)
                    }
                    for v in [6.0, -6.0] {
                        let y = yOf(v)
                        var p = Path()
                        p.move(to: CGPoint(x: 0, y: y)); p.addLine(to: CGPoint(x: size.width, y: y))
                        ctx.stroke(p, with: .color(NormalColor.grid), lineWidth: 1)
                    }
                    var p0 = Path()
                    p0.move(to: CGPoint(x: 0, y: yOf(0))); p0.addLine(to: CGPoint(x: size.width, y: yOf(0)))
                    ctx.stroke(p0, with: .color(NormalColor.gridZero), lineWidth: 1)

                    var curve = Path()
                    let pts = 200
                    for i in 0..<pts {
                        let f = 20.0 * pow(1000.0, Double(i) / Double(pts - 1))
                        let db = bands.filter(\.enabled).reduce(0.0) { $0 + BiquadEval.magnitudeDb(band: $1, freq: f, sampleRate: store.sampleRate) }
                        let pt = CGPoint(x: CGFloat(i) / CGFloat(pts - 1) * size.width, y: yOf(db.clamped(to: -15...15)))
                        if i == 0 { curve.move(to: pt) } else { curve.addLine(to: pt) }
                    }
                    ctx.stroke(curve, with: .color(corr.enabled ? NormalColor.text : Color(hex: 0x55555B)), style: StrokeStyle(lineWidth: 1.5, dash: [5, 4]))
                }
                .frame(width: pw, height: ph)
                .background(NormalColor.canvas)
                .overlay(Rectangle().strokeBorder(NormalColor.line, lineWidth: 1))
                .offset(x: gutterW)

                ZStack(alignment: .topLeading) {
                    ForEach(freqs, id: \.self) { f in
                        Text(NormalFormat.hz(f))
                            .font(NormalFont.body)
                            .foregroundStyle(Color(hex: 0x7E7E85))
                            .position(x: xOf(f), y: 8)
                    }
                }
                .frame(width: pw, height: 16)
                .offset(x: gutterW, y: ph + 6)
            }
        }
    }

    private func adjustmentRow(_ corr: Correction) -> some View {
        HStack(spacing: 22) {
            adjControl(
                label: "Strength",
                value: corr.strength,
                range: Correction.strengthRange,
                step: 5,
                role: .blue,
                display: "\(Int(corr.strength.rounded()))%",
                onReset: {
                    store.adjustCorrection(strength: 100, bassDb: corr.bass_db, tiltDb: corr.tilt_db, keepBass: corr.keep_bass)
                }
            ) { val in
                store.adjustCorrection(strength: (val / 5.0).rounded() * 5.0, bassDb: corr.bass_db, tiltDb: corr.tilt_db, keepBass: corr.keep_bass)
            }

            adjControl(
                label: "Bass",
                value: corr.bass_db,
                range: Correction.bassRange,
                step: 0.5,
                role: .green,
                display: NormalFormat.db(corr.bass_db),
                onReset: {
                    store.adjustCorrection(strength: corr.strength, bassDb: 0, tiltDb: corr.tilt_db, keepBass: corr.keep_bass)
                }
            ) { val in
                store.adjustCorrection(strength: corr.strength, bassDb: (val * 2.0).rounded() / 2.0, tiltDb: corr.tilt_db, keepBass: corr.keep_bass)
            }

            adjControl(
                label: "Tilt",
                value: corr.tilt_db,
                range: Correction.tiltRange,
                step: 0.5,
                role: .white,
                display: NormalFormat.db(corr.tilt_db),
                onReset: {
                    store.adjustCorrection(strength: corr.strength, bassDb: corr.bass_db, tiltDb: 0, keepBass: corr.keep_bass)
                }
            ) { val in
                store.adjustCorrection(strength: corr.strength, bassDb: corr.bass_db, tiltDb: (val * 2.0).rounded() / 2.0, keepBass: corr.keep_bass)
            }

            NormalButton(
                title: "Keep my bass",
                isOn: corr.keep_bass,
                hasLed: true,
                ledOn: corr.keep_bass,
                helpText: "Leaves everything below 250 Hz uncorrected"
            ) {
                store.adjustCorrection(strength: corr.strength, bassDb: corr.bass_db, tiltDb: corr.tilt_db, keepBass: !corr.keep_bass)
            }

            NormalButton(title: "Reset", disabled: !corr.isAdjusted) {
                store.resetCorrectionAdjustments()
            }
        }
        .frame(height: 40)
    }

    private func adjControl(
        label: String,
        value: Double,
        range: ClosedRange<Double>,
        step: Double,
        role: NormalColor.Role,
        display: String,
        onReset: @escaping () -> Void,
        onSet: @escaping (Double) -> Void
    ) -> some View {
        let col = NormalColor.param(role)
        let span = max(0.0001, range.upperBound - range.lowerBound)
        let frac = (value - range.lowerBound) / span
        return VStack(spacing: 2) {
            HStack {
                Text(label).font(NormalFont.body).foregroundStyle(NormalColor.dim)
                Spacer()
                NormalValueControl(
                    displayText: display,
                    editInitialText: String(format: "%.1f", value),
                    font: NormalFont.body,
                    color: col,
                    onBeginUndo: { },
                    onDeltaSteps: { steps in onSet((value + steps * step).clamped(to: range)) },
                    onCommitNumber: { v in onSet(v.clamped(to: range)) },
                    onReset: onReset
                )
            }
            NormalSegmentedSlider(
                segments: 20,
                fraction: frac,
                color: col,
                height: 10,
                onBeginUndo: { },
                onChangeFraction: { t in onSet((range.lowerBound + t * span).clamped(to: range)) },
                onReset: onReset
            )
        }
        .frame(maxWidth: .infinity)
    }

    private func outputRow(_ output: OutputItem) -> some View {
        let cur = output.is_default
        let isOff = store.deviceOff.contains(output.uid)
        let corr = store.corrections[output.uid]
        let eqBound = store.deviceProfiles[output.uid]
        let fxBound = store.deviceFxProfiles[output.uid]
        let status: String = isOff
            ? "eqx is off for this output"
            : (corr != nil ? "Corrected for \(corr!.name)" : "No correction")

        return VStack(spacing: 8) {
            HStack(spacing: 12) {
                NormalPictogram(kind: outputIconKind(output.name), color: cur ? NormalColor.text : NormalColor.dim)

                VStack(alignment: .leading, spacing: 2) {
                    NormalMarquee(text: output.name, font: NormalFont.body, color: cur ? NormalColor.text : NormalColor.mid)
                    Text(status).font(NormalFont.body).foregroundStyle(NormalColor.dim).lineLimit(1)
                }
                .frame(maxWidth: .infinity, alignment: .leading)

                NormalButton(
                    title: "Process this output",
                    isOn: !isOff,
                    hasLed: true,
                    ledOn: !isOff,
                    small: true,
                    width: 168,
                    helpText: "When off, sound on this output is never processed"
                ) {
                    store.setDeviceOff(uid: output.uid, off: !isOff)
                    ui.showToast(isOff ? "eqx processes \(output.name)" : "eqx is off for \(output.name)")
                }

                Group {
                    if cur {
                        HStack(spacing: 8) {
                            NormalLed(on: true)
                            Text("Playing here").font(NormalFont.body).foregroundStyle(NormalColor.text)
                            Spacer()
                        }
                    } else {
                        NormalButton(title: "Play through this", small: true) {
                            store.setOutput(output.uid)
                            ui.showToast("Playing through \(output.name)")
                        }
                    }
                }
                .frame(width: 146, alignment: .leading)

                if !narrow {
                    presetBindingsPair(uid: output.uid, name: output.name, eqVal: eqBound, fxVal: fxBound, width: 132, disabled: isOff)
                }
            }

            if narrow {
                HStack(spacing: 8) {
                    Color.clear.frame(width: 28, height: 1)
                    presetBindingsPair(uid: output.uid, name: output.name, eqVal: eqBound, fxVal: fxBound, width: 150, disabled: isOff)
                    Spacer()
                }
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .frame(minHeight: 50)
        .background(cur ? NormalColor.sel : Color.clear)
    }

    private func presetBindingsPair(uid: String?, name: String, eqVal: String?, fxVal: String?, width: CGFloat, disabled: Bool) -> some View {
        HStack(spacing: 8) {
            presetBindingDropdown(kind: .eq, current: eqVal, title: uid == nil ? "EQ preset for other outputs" : "EQ preset when \(name) connects", width: width, disabled: disabled) { val in
                let chosen = val.isEmpty ? nil : val
                if let uid {
                    store.setDeviceProfile(uid: uid, preset: chosen, kind: .eq)
                    ui.showToast(chosen != nil ? "\(name) will load EQ \(chosen!)" : "\(name) keeps the current EQ")
                } else {
                    store.setFallbackPreset(chosen, kind: .eq)
                    ui.showToast(chosen != nil ? "Other outputs load EQ \(chosen!)" : "Other outputs keep the current EQ")
                }
            }

            presetBindingDropdown(kind: .fx, current: fxVal, title: uid == nil ? "Effect preset for other outputs" : "Effect preset when \(name) connects", width: width, disabled: disabled) { val in
                let chosen = val.isEmpty ? nil : val
                if let uid {
                    store.setDeviceProfile(uid: uid, preset: chosen, kind: .fx)
                    ui.showToast(chosen != nil ? "\(name) will load effects \(chosen!)" : "\(name) keeps the current effects")
                } else {
                    store.setFallbackPreset(chosen, kind: .fx)
                    ui.showToast(chosen != nil ? "Other outputs load effects \(chosen!)" : "Other outputs keep the current effects")
                }
            }
        }
    }

    private func presetBindingDropdown(kind: PresetKind, current: String?, title: String, width: CGFloat, disabled: Bool, onSelect: @escaping (String) -> Void) -> some View {
        HStack(spacing: 8) {
            Text(kind == .fx ? "Effects" : "EQ")
                .font(NormalFont.body)
                .foregroundStyle(NormalColor.dim)
                .fixedSize(horizontal: true, vertical: false)
            NormalMenuButton(
                width: width,
                small: true,
                disabled: disabled,
                helpText: disabled ? "eqx is off for this output" : title
            ) {
                let yours = store.userPresetsList(for: kind)
                let builtIn = store.builtinPresetsList(for: kind)
                NormalMenuOption(title: "Keep current", isSelected: current == nil) {
                    onSelect("")
                }
                if !yours.isEmpty {
                    Section(kind == .fx ? "Your effect presets" : "Your EQ presets") {
                        ForEach(yours, id: \.self) { name in
                            NormalMenuOption(title: name, note: store.presetNote(name, kind: kind), isSelected: name == current) {
                                onSelect(name)
                            }
                        }
                    }
                }
                if !builtIn.isEmpty {
                    Section("Built in") {
                        ForEach(builtIn, id: \.self) { name in
                            NormalMenuOption(title: name, note: store.presetNote(name, kind: kind), isSelected: name == current) {
                                onSelect(name)
                            }
                        }
                    }
                }
            } label: {
                NormalMarquee(text: current ?? "Keep current", font: NormalFont.body, color: NormalColor.text)
            }
        }
    }

    private var fallbackRow: some View {
        HStack(spacing: 12) {
            Color.clear.frame(width: 16, height: 1)
            Text("Outputs without their own presets use")
                .font(NormalFont.body).foregroundStyle(NormalColor.mid)
                .frame(maxWidth: .infinity, alignment: .leading)
            presetBindingsPair(uid: nil, name: "", eqVal: store.fallbackPreset, fxVal: store.fallbackFxPreset, width: 170, disabled: false)
        }
        .padding(.horizontal, 10)
        .frame(height: 44)
    }

    // MARK: - Find Correction View

    private func findView(inset: CGFloat) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: 14) {
                NormalButton(title: "← Back") {
                    ui.hpFindView = false
                }
                .accessibilityLabel("Back")
                Text("Find a correction for \(store.currentOutputName)")
                    .font(NormalFont.body).foregroundStyle(NormalColor.text)
                Spacer()
            }
            .padding(.horizontal, inset)
            .frame(height: 40)
            Rectangle().fill(NormalColor.line).frame(height: 1)

            ScrollView {
                HStack(alignment: .top, spacing: 40) {
                    // Left: Saved + Import
                    VStack(alignment: .leading, spacing: 6) {
                        NormalSectionHeader("Saved headphones")
                        if store.savedCorrections.isEmpty {
                            Text("None saved yet.")
                                .font(NormalFont.body).foregroundStyle(NormalColor.dim)
                                .padding(.vertical, 8)
                        } else {
                            let fq = savedFilter.trimmingCharacters(in: .whitespaces).lowercased()
                            let filteredSaved = fq.isEmpty
                                ? store.savedCorrections
                                : store.savedCorrections.filter {
                                    $0.name.lowercased().contains(fq) || $0.source.lowercased().contains(fq)
                                }
                            TextField("Filter saved corrections…", text: $savedFilter)
                                .textFieldStyle(.plain)
                                .font(NormalFont.body)
                                .foregroundStyle(NormalColor.text)
                                .padding(.horizontal, 10)
                                .frame(height: 30)
                                .background(NormalColor.canvas)
                                .overlay(Rectangle().strokeBorder(NormalColor.faint, lineWidth: 1))
                                .padding(.bottom, 4)

                            ForEach(filteredSaved, id: \.name) { item in
                                let isCurrent = store.settings.correction?.name == item.name
                                Button {
                                    store.useSavedCorrection(item.name)
                                    ui.hpFindView = false
                                    ui.showToast("Correcting for \(item.name)")
                                } label: {
                                    HStack(spacing: 12) {
                                        Circle().fill(isCurrent ? NormalColor.text : Color.clear).frame(width: 7, height: 7)
                                        NormalMarquee(text: item.name, font: NormalFont.body, color: isCurrent ? NormalColor.text : NormalColor.mid)
                                        if !item.source.isEmpty {
                                            Text("From \(item.source)").font(NormalFont.body).foregroundStyle(NormalColor.dim)
                                        }
                                    }
                                    .padding(.horizontal, 10)
                                    .frame(height: 34)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .background(isCurrent ? NormalColor.sel : Color.clear)
                                    .contentShape(Rectangle())
                                }
                                .buttonStyle(.plain)
                            }
                        }

                        NormalSectionHeader("Import a file")
                            .padding(.top, 16)

                        Button {
                            pickCorrectionFile()
                        } label: {
                            HStack(spacing: 12) {
                                NormalPictogram(kind: .doc, color: NormalColor.mid)
                                Text("Drop a ParametricEQ.txt, APO, Peace, or REW file here, or click to choose one.")
                                    .font(NormalFont.body).foregroundStyle(NormalColor.mid)
                                    .multilineTextAlignment(.leading)
                                Spacer()
                            }
                            .padding(.horizontal, 14)
                            .frame(height: 64)
                            .frame(maxWidth: .infinity)
                            .overlay(
                                Rectangle().strokeBorder(
                                    dropTargeted ? NormalColor.accent() : Color(hex: 0x55555B),
                                    style: StrokeStyle(lineWidth: 1, dash: [5, 4])
                                )
                            )
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .onDrop(of: [.fileURL], isTargeted: $dropTargeted) { providers in
                            handleDrop(providers)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .topLeading)

                    // Right: Online search (AutoEq & Spinorama)
                    VStack(alignment: .leading, spacing: 8) {
                        NormalSectionHeader("Search online")
                        HStack(spacing: 8) {
                            NormalButton(title: "Headphones (AutoEq)", isOn: onlineSource == "autoeq", hasLed: true, ledOn: onlineSource == "autoeq") {
                                onlineSource = "autoeq"
                                if !onlineQuery.trimmingCharacters(in: .whitespaces).isEmpty {
                                    store.searchOnline(source: "autoeq", query: onlineQuery)
                                }
                            }
                            NormalButton(title: "Speakers (Spinorama)", isOn: onlineSource == "spinorama", hasLed: true, ledOn: onlineSource == "spinorama") {
                                onlineSource = "spinorama"
                                if !onlineQuery.trimmingCharacters(in: .whitespaces).isEmpty {
                                    store.searchOnline(source: "spinorama", query: onlineQuery)
                                }
                            }
                        }

                        HStack(spacing: 8) {
                            HStack(spacing: 6) {
                                NormalPictogram(kind: .search, color: NormalColor.dim)
                                TextField(onlineSource == "spinorama" ? "Search speakers (e.g. Genelec 8030C)" : "Search headphones (e.g. HD 650 oratory)", text: Binding(
                                    get: { onlineQuery },
                                    set: { q in
                                        onlineQuery = q
                                        searchDebounce?.cancel()
                                        let src = onlineSource
                                        searchDebounce = Task {
                                            try? await Task.sleep(for: .milliseconds(220))
                                            if !Task.isCancelled {
                                                await MainActor.run {
                                                    store.searchOnline(source: src, query: q)
                                                }
                                            }
                                        }
                                    }
                                ))
                                .textFieldStyle(.plain)
                                .font(NormalFont.body)
                                .foregroundStyle(NormalColor.text)
                                .onSubmit { store.searchOnline(source: onlineSource, query: onlineQuery) }
                            }
                            .padding(.horizontal, 10)
                            .frame(height: 34)
                            .background(NormalColor.canvas)
                            .overlay(Rectangle().strokeBorder(NormalColor.faint, lineWidth: 1))

                            NormalButton(title: "Refresh", small: true) {
                                let q = onlineQuery.trimmingCharacters(in: .whitespaces)
                                store.searchOnline(source: onlineSource, query: q.isEmpty ? (onlineSource == "spinorama" ? "Genelec" : "HD 650") : q, refresh: true)
                                ui.showToast("Refreshing \(onlineSource == "spinorama" ? "Spinorama" : "AutoEq") index…")
                            }
                        }

                        if store.autoEqSearching {
                            Text("Searching…")
                                .font(NormalFont.body).foregroundStyle(NormalColor.mid)
                                .padding(.vertical, 6)
                        } else if store.autoEqHits.isEmpty {
                            Text(onlineQuery.trimmingCharacters(in: .whitespaces).isEmpty
                                 ? (onlineSource == "spinorama" ? "Search ~1,400 speaker measurements from Spinorama." : "Search ~5,000 headphone profiles from AutoEq.")
                                 : "No matching profiles.")
                                .font(NormalFont.body).foregroundStyle(NormalColor.dim)
                                .padding(.vertical, 6)
                        } else {
                            VStack(spacing: 2) {
                                ForEach(store.autoEqHits.prefix(25)) { hit in
                                    let inUse = store.settings.correction?.path == hit.path || store.settings.correction?.name == hit.name
                                    HStack(spacing: 10) {
                                        VStack(alignment: .leading, spacing: 2) {
                                            NormalMarquee(text: hit.name, font: NormalFont.body, color: inUse ? NormalColor.text : NormalColor.mid)
                                            Text(hit.source)
                                                .font(NormalFont.body).foregroundStyle(NormalColor.dim)
                                        }
                                        .frame(maxWidth: .infinity, alignment: .leading)

                                        if onlineSource == "autoeq" {
                                            NormalButton(title: store.autoEqDownloadingIr == hit.path ? "…" : "IR .wav", small: true, disabled: store.autoEqDownloadingIr != nil) {
                                                store.downloadAutoEqIr(hit, linearPhase: false, apply: true) { r in
                                                    if r?.ok == true {
                                                        ui.showToast("Downloaded & applied IR for \(hit.name)")
                                                    }
                                                }
                                            }
                                            .accessibilityLabel(store.autoEqDownloadingIr == hit.path ? "Downloading IR for \(hit.name)" : "Download IR .wav for \(hit.name)")
                                        }
                                        if inUse {
                                            Text("In use").font(NormalFont.body).foregroundStyle(NormalColor.accent())
                                        } else {
                                            NormalButton(title: store.autoEqApplying == hit.path ? "…" : "Apply", isOn: true, small: true, disabled: store.autoEqApplying != nil) {
                                                store.applyOnline(source: onlineSource, hit: hit)
                                                ui.hpFindView = false
                                                ui.showToast("Applying \(hit.name)…")
                                            }
                                            .accessibilityLabel(store.autoEqApplying == hit.path ? "Applying \(hit.name)" : "Apply \(hit.name)")
                                        }
                                    }
                                    .padding(.horizontal, 10)
                                    .frame(height: 44)
                                    .background(inUse ? NormalColor.sel : Color.clear)
                                }
                            }
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .topLeading)
                }
                .padding(.horizontal, inset)
                .padding(.vertical, 18)
            }
        }
    }

    private func suggestionBanner(_ sug: AutoEqSuggestion) -> some View {
        HStack(spacing: 14) {
            NormalPictogram(kind: .phone, color: NormalColor.accent())
            VStack(alignment: .leading, spacing: 2) {
                Text("Correct for \(sug.hit.name)?")
                    .font(NormalFont.body).foregroundStyle(NormalColor.text)
                Text("AutoEq has a measurement from \(sug.hit.source).")
                    .font(NormalFont.body).foregroundStyle(NormalColor.mid)
            }
            Spacer()
            NormalButton(title: "Not now", small: true) { store.dismissSuggestion() }
            NormalButton(title: store.autoEqApplying == sug.hit.path ? "…" : "Correct them", isOn: true, small: true, disabled: store.autoEqApplying != nil) {
                store.applyAutoEq(sug.hit)
                ui.showToast("Applying \(sug.hit.name)…")
            }
            .accessibilityLabel(store.autoEqApplying == sug.hit.path ? "Applying \(sug.hit.name)" : "Correct for \(sug.hit.name)")
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .background(NormalColor.canvas)
        .overlay(Rectangle().strokeBorder(NormalColor.line, lineWidth: 1))
    }

    private func pickCorrectionFile() {
        let p = NSOpenPanel()
        p.allowedContentTypes = [.plainText] + ["peace", "aupreset", "apo"].compactMap { UTType(filenameExtension: $0) }
        p.allowsMultipleSelection = false
        p.message = "Choose a ParametricEQ.txt, APO, Peace, or REW correction file"
        p.begin { resp in
            guard resp == .OK, let url = p.url else { return }
            importCorrectionFile(url)
        }
    }

    private func handleDrop(_ providers: [NSItemProvider]) -> Bool {
        guard let item = providers.first(where: { $0.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) }) else {
            return false
        }
        item.loadItem(forTypeIdentifier: UTType.fileURL.identifier, options: nil) { data, _ in
            guard let urlData = data as? Data, let url = URL(dataRepresentation: urlData, relativeTo: nil) else { return }
            Task { @MainActor in importCorrectionFile(url) }
        }
        return true
    }

    private func importCorrectionFile(_ url: URL) {
        let name = url.deletingPathExtension().lastPathComponent
        store.importCorrection(from: url)
        ui.hpFindView = false
        ui.showToast("Imported \(name)")
    }

    private func outputIconKind(_ name: String) -> NormalIconKind {
        let n = name.lowercased()
        if n.contains("macbook") || n.contains("built-in") || n.contains("speaker") { return .laptop }
        if n.contains("external") || n.contains("jack") || n.contains("line") { return .jack }
        return .phones
    }
}
