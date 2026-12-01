import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct TeHeadphonesPage: View {
    @Bindable var store: EqxStore
    @Bindable var ui: TeUiState
    var narrow: Bool
    var wide: Bool

    @State private var searchDebounce: Task<Void, Never>? = nil
    @State private var dropTargeted = false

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
                Text("Headphones").font(TeFont.body).foregroundStyle(TeColor.text)
                Text("Each output keeps its own correction. Presets don't change it.")
                    .font(TeFont.body)
                    .foregroundStyle(TeColor.mid)
                    .lineLimit(1)
                Spacer()
            }
            .padding(.horizontal, inset)
            .frame(height: 40)
            Rectangle().fill(TeColor.line).frame(height: 1)

            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    topCorrectionArea
                        .frame(minHeight: store.settings.correction != nil ? 250 : 180, alignment: .topLeading)

                    TeSectionHeader("Outputs")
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
                            .font(TeFont.body)
                            .foregroundStyle(TeColor.dim)
                        TeMarquee(text: corr.name, font: TeFont.big, color: TeColor.text)
                        Text(corr.source.isEmpty
                             ? "\(corr.bands.count) filters."
                             : "Measured by \(corr.source), \(corr.bands.count) filters.")
                            .font(TeFont.body)
                            .foregroundStyle(TeColor.mid)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)

                    HStack(spacing: 8) {
                        TeButton(
                            title: corr.enabled ? "Correction on" : "Correction off",
                            isOn: corr.enabled,
                            hasLed: true,
                            ledOn: corr.enabled,
                            width: 150
                        ) {
                            store.setCorrectionEnabled(!corr.enabled)
                        }
                        TeButton(title: "Change") {
                            ui.hpFindView = true
                            triggerSearch(ui.hpQuery)
                        }
                        TeButton(title: "Remove") {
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
        } else if let sug = store.suggestion, sug.outputUid == store.currentOutputUid {
            VStack(alignment: .leading, spacing: 8) {
                Text("Correction for \(store.currentOutputName)")
                    .font(TeFont.body).foregroundStyle(TeColor.dim)
                Text("Correct for \(sug.hit.name)?")
                    .font(TeFont.big).foregroundStyle(TeColor.text)
                Text("AutoEq has a measurement of these headphones from \(sug.hit.source). Correction flattens their frequency response so presets sound as intended.")
                    .font(TeFont.body).foregroundStyle(TeColor.mid)
                    .frame(maxWidth: 640, alignment: .leading)
                HStack(spacing: 8) {
                    TeButton(title: "Correct them", isOn: true) {
                        store.applyAutoEq(sug.hit)
                        ui.showToast("Correcting for \(sug.hit.name)")
                    }
                    TeButton(title: "Choose another") {
                        ui.hpFindView = true
                        triggerSearch(ui.hpQuery)
                    }
                    TeButton(title: "Not now") {
                        store.dismissSuggestion()
                        ui.showToast("eqx won't ask again for this output")
                    }
                }
                .padding(.top, 6)
            }
        } else {
            let isBuiltinSpeaker = store.currentOutputName.lowercased().contains("macbook")
                || store.currentOutputName.lowercased().contains("built-in")
            VStack(alignment: .leading, spacing: 8) {
                Text("Correction for \(store.currentOutputName)")
                    .font(TeFont.body).foregroundStyle(TeColor.dim)
                Text("No correction")
                    .font(TeFont.big).foregroundStyle(TeColor.text)
                Text(isBuiltinSpeaker
                     ? "Built-in speakers don't need a headphone correction. Speaker boost in Effects can help them."
                     : "eqx can't tell which headphones these are. Pick saved ones, search AutoEq or import a ParametricEQ.txt file.")
                    .font(TeFont.body).foregroundStyle(TeColor.mid)
                    .frame(maxWidth: 640, alignment: .leading)
                HStack(spacing: 8) {
                    TeButton(title: "Find a correction") {
                        ui.hpFindView = true
                        triggerSearch(ui.hpQuery)
                    }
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
                            .font(TeFont.body)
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
                        ctx.stroke(p, with: .color(TeColor.grid), lineWidth: 1)
                    }
                    for v in [6.0, -6.0] {
                        let y = yOf(v)
                        var p = Path()
                        p.move(to: CGPoint(x: 0, y: y)); p.addLine(to: CGPoint(x: size.width, y: y))
                        ctx.stroke(p, with: .color(TeColor.grid), lineWidth: 1)
                    }
                    var p0 = Path()
                    p0.move(to: CGPoint(x: 0, y: yOf(0))); p0.addLine(to: CGPoint(x: size.width, y: yOf(0)))
                    ctx.stroke(p0, with: .color(TeColor.gridZero), lineWidth: 1)

                    var curve = Path()
                    let pts = 200
                    for i in 0..<pts {
                        let f = 20.0 * pow(1000.0, Double(i) / Double(pts - 1))
                        let db = bands.filter(\.enabled).reduce(0.0) { $0 + BiquadEval.magnitudeDb(band: $1, freq: f, sampleRate: store.sampleRate) }
                        let pt = CGPoint(x: CGFloat(i) / CGFloat(pts - 1) * size.width, y: yOf(db.clamped(to: -15...15)))
                        if i == 0 { curve.move(to: pt) } else { curve.addLine(to: pt) }
                    }
                    ctx.stroke(curve, with: .color(corr.enabled ? TeColor.text : Color(hex: 0x55555B)), style: StrokeStyle(lineWidth: 1.5, dash: [5, 4]))
                }
                .frame(width: pw, height: ph)
                .background(TeColor.canvas)
                .overlay(Rectangle().strokeBorder(TeColor.line, lineWidth: 1))
                .offset(x: gutterW)

                ZStack(alignment: .topLeading) {
                    ForEach(freqs, id: \.self) { f in
                        Text(TeFormat.hz(f))
                            .font(TeFont.body)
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
                display: TeFormat.db(corr.bass_db),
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
                display: TeFormat.db(corr.tilt_db),
                onReset: {
                    store.adjustCorrection(strength: corr.strength, bassDb: corr.bass_db, tiltDb: 0, keepBass: corr.keep_bass)
                }
            ) { val in
                store.adjustCorrection(strength: corr.strength, bassDb: corr.bass_db, tiltDb: (val * 2.0).rounded() / 2.0, keepBass: corr.keep_bass)
            }

            TeButton(
                title: "Keep my bass",
                isOn: corr.keep_bass,
                hasLed: true,
                ledOn: corr.keep_bass,
                helpText: "Leaves everything below 250 Hz uncorrected"
            ) {
                store.adjustCorrection(strength: corr.strength, bassDb: corr.bass_db, tiltDb: corr.tilt_db, keepBass: !corr.keep_bass)
            }

            TeButton(title: "Reset", disabled: !corr.isAdjusted) {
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
        role: TeColor.Role,
        display: String,
        onReset: @escaping () -> Void,
        onSet: @escaping (Double) -> Void
    ) -> some View {
        let col = TeColor.param(role)
        let span = max(0.0001, range.upperBound - range.lowerBound)
        let frac = (value - range.lowerBound) / span
        return VStack(spacing: 2) {
            HStack {
                Text(label).font(TeFont.body).foregroundStyle(TeColor.dim)
                Spacer()
                TeValueControl(
                    displayText: display,
                    editInitialText: String(format: "%.1f", value),
                    font: TeFont.body,
                    color: col,
                    onBeginUndo: { },
                    onDeltaSteps: { steps in onSet((value + steps * step).clamped(to: range)) },
                    onCommitNumber: { v in onSet(v.clamped(to: range)) },
                    onReset: onReset
                )
            }
            TeSegmentedSlider(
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
                TePictogram(kind: outputIconKind(output.name), color: cur ? TeColor.text : TeColor.dim)

                VStack(alignment: .leading, spacing: 2) {
                    TeMarquee(text: output.name, font: TeFont.body, color: cur ? TeColor.text : TeColor.mid)
                    Text(status).font(TeFont.body).foregroundStyle(TeColor.dim).lineLimit(1)
                }
                .frame(maxWidth: .infinity, alignment: .leading)

                TeButton(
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
                            TeLed(on: true)
                            Text("Playing here").font(TeFont.body).foregroundStyle(TeColor.text)
                            Spacer()
                        }
                    } else {
                        TeButton(title: "Play through this", small: true) {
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
        .background(cur ? TeColor.sel : Color.clear)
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
                .font(TeFont.body)
                .foregroundStyle(TeColor.dim)
                .fixedSize(horizontal: true, vertical: false)
            TeDropdownButton(
                title: title,
                items: {
                    let list = store.presetsList(for: kind)
                    let yours = list.filter { store.isUserPreset($0, kind: kind) }
                    let builtIn = list.filter { !store.isUserPreset($0, kind: kind) }
                    var items = [TeDropdownItem(label: "Keep current", value: "", isSelected: current == nil)]
                    if !yours.isEmpty {
                        items.append(.group(kind == .fx ? "Your effect presets" : "Your EQ presets"))
                        items.append(contentsOf: yours.map {
                            TeDropdownItem(label: $0, value: $0, note: store.presetNote($0, kind: kind), isSelected: $0 == current)
                        })
                    }
                    if !builtIn.isEmpty {
                        items.append(.group("Built in"))
                        items.append(contentsOf: builtIn.map {
                            TeDropdownItem(label: $0, value: $0, note: store.presetNote($0, kind: kind), isSelected: $0 == current)
                        })
                    }
                    return items
                },
                width: width,
                small: true,
                menuWidth: 280,
                disabled: disabled,
                helpText: disabled ? "eqx is off for this output" : title,
                onSelect: onSelect
            ) {
                TeMarquee(text: current ?? "Keep current", font: TeFont.body, color: TeColor.text)
            }
        }
    }

    private var fallbackRow: some View {
        HStack(spacing: 12) {
            Color.clear.frame(width: 16, height: 1)
            Text("Outputs without their own presets use")
                .font(TeFont.body).foregroundStyle(TeColor.mid)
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
                TeButton(title: "← Back") {
                    ui.hpFindView = false
                }
                Text("Find a correction for \(store.currentOutputName)")
                    .font(TeFont.body).foregroundStyle(TeColor.text)
                Spacer()
            }
            .padding(.horizontal, inset)
            .frame(height: 40)
            Rectangle().fill(TeColor.line).frame(height: 1)

            ScrollView {
                HStack(alignment: .top, spacing: 40) {
                    // Left: Saved + Import
                    VStack(alignment: .leading, spacing: 6) {
                        TeSectionHeader("Saved headphones")
                        if store.savedCorrections.isEmpty {
                            Text("None saved yet.")
                                .font(TeFont.body).foregroundStyle(TeColor.dim)
                                .padding(.vertical, 8)
                        } else {
                            ForEach(store.savedCorrections, id: \.name) { item in
                                let isCurrent = store.settings.correction?.name == item.name
                                Button {
                                    store.useSavedCorrection(item.name)
                                    ui.hpFindView = false
                                    ui.showToast("Correcting for \(item.name)")
                                } label: {
                                    HStack(spacing: 12) {
                                        Circle().fill(isCurrent ? TeColor.text : Color.clear).frame(width: 7, height: 7)
                                        TeMarquee(text: item.name, font: TeFont.body, color: isCurrent ? TeColor.text : TeColor.mid)
                                        if !item.source.isEmpty {
                                            Text("From \(item.source)").font(TeFont.body).foregroundStyle(TeColor.dim)
                                        }
                                    }
                                    .padding(.horizontal, 10)
                                    .frame(height: 34)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .background(isCurrent ? TeColor.sel : Color.clear)
                                    .contentShape(Rectangle())
                                }
                                .buttonStyle(.plain)
                            }
                        }

                        TeSectionHeader("Import a file")
                            .padding(.top, 16)

                        Button {
                            pickCorrectionFile()
                        } label: {
                            HStack(spacing: 12) {
                                TePictogram(kind: .doc, color: TeColor.mid)
                                Text("Drop a ParametricEQ.txt file here, or click to choose one.")
                                    .font(TeFont.body).foregroundStyle(TeColor.mid)
                                    .multilineTextAlignment(.leading)
                                Spacer()
                            }
                            .padding(.horizontal, 14)
                            .frame(height: 64)
                            .frame(maxWidth: .infinity)
                            .overlay(
                                Rectangle().strokeBorder(
                                    dropTargeted ? TeColor.accent() : Color(hex: 0x55555B),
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

                    // Right: Search AutoEq
                    VStack(alignment: .leading, spacing: 8) {
                        TeSectionHeader("Search AutoEq")

                        HStack(spacing: 10) {
                            TePictogram(kind: .search, color: TeColor.dim)
                            TextField("Headphone model", text: Binding(
                                get: { ui.hpQuery },
                                set: { next in
                                    ui.hpQuery = next
                                    triggerSearch(next)
                                }
                            ))
                            .textFieldStyle(.plain)
                            .font(TeFont.body)
                            .foregroundStyle(TeColor.text)

                            Text(store.autoEqSearching ? "Searching…" : "\(groupedHits.count) models")
                                .font(TeFont.body).foregroundStyle(TeColor.dim)
                        }
                        .padding(.horizontal, 10)
                        .frame(height: 34)
                        .background(TeColor.canvas)
                        .overlay(Rectangle().strokeBorder(TeColor.faint, lineWidth: 1))

                        Text("Some models were measured by more than one source. Pick a source to use it.")
                            .font(TeFont.body).foregroundStyle(TeColor.dim)
                            .padding(.top, 2)

                        if groupedHits.isEmpty {
                            Text(store.autoEqSearching ? "Searching AutoEq…" : "No measurements match. Try a shorter name.")
                                .font(TeFont.body).foregroundStyle(TeColor.mid)
                                .padding(.vertical, 10)
                        } else {
                            ForEach(groupedHits.prefix(12), id: \.name) { group in
                                HStack(spacing: 8) {
                                    TeMarquee(text: group.name, font: TeFont.body, color: TeColor.text)
                                    ForEach(group.hits) { hit in
                                        TeButton(title: hit.source.isEmpty ? "Apply" : hit.source, small: true) {
                                            store.applyAutoEq(hit)
                                            ui.hpFindView = false
                                            ui.showToast("\(hit.name) applied")
                                        }
                                    }
                                }
                                .padding(.horizontal, 4)
                                .frame(height: 34)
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

    private struct HitGroup {
        var name: String
        var hits: [AutoEqHit]
    }

    private var groupedHits: [HitGroup] {
        var groups: [String: [AutoEqHit]] = [:]
        var order: [String] = []
        for h in store.autoEqHits {
            if groups[h.name] == nil { order.append(h.name) }
            groups[h.name, default: []].append(h)
        }
        return order.map { HitGroup(name: $0, hits: groups[$0] ?? []) }
    }

    private func triggerSearch(_ query: String) {
        searchDebounce?.cancel()
        searchDebounce = Task {
            try? await Task.sleep(for: .milliseconds(160))
            if !Task.isCancelled {
                store.searchAutoEq(query.isEmpty ? "HD" : query)
            }
        }
    }

    private func pickCorrectionFile() {
        let p = NSOpenPanel()
        p.allowedContentTypes = [.plainText]
        p.allowsMultipleSelection = false
        p.message = "Choose a ParametricEQ.txt headphone correction file"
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

    private func outputIconKind(_ name: String) -> TeIconKind {
        let n = name.lowercased()
        if n.contains("macbook") || n.contains("built-in") || n.contains("speaker") { return .laptop }
        if n.contains("external") || n.contains("jack") || n.contains("line") { return .jack }
        return .phones
    }
}
