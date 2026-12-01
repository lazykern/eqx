import AppKit
import Foundation
import Observation

struct AutoEqSuggestion: Equatable {
    var outputUid: String
    var hit: AutoEqHit
}

@MainActor
@Observable
final class EqxStore {
    var settings = EqSettings()
    var status: Status? = nil
    var connected = false
    var presets: [String] = []
    var apps: [AppInfo] = []
    var outputs: [OutputItem] = []
    var audioUnits: [AuItem] = []
    var audioUnitsLoading = false
    var deviceProfiles: [String: String] = [:]
    var corrections: [String: Correction] = [:]
    var library: [String: Correction] = [:]
    var savedCorrections: [Correction] { library.values.sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending } }
    var autoEqHits: [AutoEqHit] = []
    var autoEqSearching = false
    var autoEqApplying: String? = nil
    var suggestion: AutoEqSuggestion? = nil
    private var suggestionCheckedFor: String = ""

    var selectedBandIndex: Int? = 0
    var undoStack: [EqSettings] = []
    var redoStack: [EqSettings] = []
    var message: String = ""

    // Compare (A/B) and hold-to-bypass. While comparing, `settings` is the slot being heard and edited.
    var comparing = false
    var compareIsB = false
    var compareOther: EqSettings? = nil
    var levelMatch = true
    var holdBypass = false

    var peakOutL: Double = -90.0
    var peakOutR: Double = -90.0
    var clipL = false
    var clipR = false
    var spectrumPeaks: [Float] = []

    private var prevAppGains: [String: Double] = [:]
    private var iconCache: [String: NSImage] = [:]
    private var subscription: SocketClient.Subscription?
    private var pushWorkItem: DispatchWorkItem?
    private var refreshTimer: Timer?
    private var lastLocalEdit = Date.distantPast
    private var lastPeakUpdate = Date()

    var activePreset: String {
        let p = status?.active_preset ?? ""
        return p.isEmpty ? "Custom" : p
    }

    var currentOutput: OutputItem? { outputs.first(where: { $0.is_default }) }

    var currentOutputName: String {
        if let s = status, !s.output_name.isEmpty { return s.output_name }
        return currentOutput?.name ?? "No output"
    }

    var currentOutputUid: String { status?.output_uid.isEmpty == false ? status!.output_uid : (currentOutput?.uid ?? "") }

    /// Live updates (meters, spectrum, metadata polling). The menu bar agent only runs them while visible.
    var isLive: Bool { subscription != nil }

    func start() {
        guard subscription == nil else { return }
        refreshAll()
        let sub = SocketClient.Subscription()
        subscription = sub
        sub.start { [weak self] st in
            Task { @MainActor [weak self] in
                guard let self else { return }
                let wasConnected = self.connected
                self.status = st
                self.connected = st != nil
                if let st { self.updatePeaks(st) }
                if !wasConnected && self.connected { self.refreshAll() }
            }
        }
        let t = Timer(timeInterval: 1.5, repeats: true) { [weak self] _ in
            Task { @MainActor [weak self] in self?.refreshMetadata() }
        }
        RunLoop.main.add(t, forMode: .common)
        refreshTimer = t
    }

    func stop() {
        subscription?.stop()
        subscription = nil
        refreshTimer?.invalidate()
        refreshTimer = nil
    }

    /// Toggles processing from fresh daemon state; used by the global shortcut when the UI may be stale.
    func toggleEnabledFromDaemon() {
        DispatchQueue.global(qos: .userInitiated).async {
            guard var s = SocketClient.call(["cmd": "get"])?.settings else { return }
            s.bypass.toggle()
            let r = SocketClient.callSet(settings: s)
            Task { @MainActor [weak self] in
                if let st = r?.settings { self?.settings = st } else { self?.settings.bypass = s.bypass }
            }
        }
    }

    private func updatePeaks(_ s: Status) {
        let now = Date()
        let dt = now.timeIntervalSince(lastPeakUpdate)
        lastPeakUpdate = now
        let decay = dt * 12.0
        func toDb(_ v: Double) -> Double { v <= 1e-7 ? -90.0 : 20.0 * log10(v) }
        peakOutL = max(toDb(max(s.out_l_peak, s.out_l_rms)), peakOutL - decay)
        peakOutR = max(toDb(max(s.out_r_peak, s.out_r_rms)), peakOutR - decay)
        if s.out_l_peak >= 0.999 { clipL = true }
        if s.out_r_peak >= 0.999 { clipR = true }
        if s.spectrum.isEmpty {
            if !spectrumPeaks.isEmpty { spectrumPeaks.removeAll() }
        } else if spectrumPeaks.count != s.spectrum.count {
            spectrumPeaks = s.spectrum
        } else {
            let d = Float(dt * 18.0)
            for i in 0..<s.spectrum.count { spectrumPeaks[i] = max(s.spectrum[i], spectrumPeaks[i] - d) }
        }
        if s.output_uid != suggestionCheckedFor { checkSuggestion(uid: s.output_uid, name: s.output_name) }
    }

    func clearClip() {
        clipL = false
        clipR = false
    }

    func refreshAll() {
        fetchMetadata(includeSettings: true)
    }

    func refreshMetadata() {
        fetchMetadata(includeSettings: Date().timeIntervalSince(lastLocalEdit) > 1.2 && !comparing && !holdBypass)
    }

    func refreshNow() {
        apply(Self.fetch(includeSettings: true, timeoutMs: 300))
    }

    private typealias Snapshot = (g: Response?, p: Response?, a: Response?, o: Response?, d: Response?, c: Response?, st: Response?)

    nonisolated private static func fetch(includeSettings: Bool, timeoutMs: Int = 2000) -> Snapshot {
        let t = timeoutMs
        let p = SocketClient.call(["cmd": "list_presets"], timeoutMs: t)
        guard p != nil else { return (nil, nil, nil, nil, nil, nil, nil) }
        return (includeSettings ? SocketClient.call(["cmd": "get"], timeoutMs: t) : nil, p,
                SocketClient.call(["cmd": "list_apps"], timeoutMs: t), SocketClient.call(["cmd": "list_outputs"], timeoutMs: t),
                SocketClient.call(["cmd": "list_device_profiles"], timeoutMs: t), SocketClient.call(["cmd": "list_corrections"], timeoutMs: t),
                SocketClient.call(["cmd": "status"], timeoutMs: t))
    }

    private func fetchMetadata(includeSettings: Bool) {
        DispatchQueue.global(qos: .utility).async {
            let snap = Self.fetch(includeSettings: includeSettings)
            Task { @MainActor [weak self] in self?.apply(snap) }
        }
    }

    private func apply(_ snap: Snapshot) {
        connected = snap.p != nil
        if let st = snap.st?.status { status = st }
        if let s = snap.g?.settings, Date().timeIntervalSince(lastLocalEdit) > 1.2, !comparing, !holdBypass, s != settings {
            settings = s
            if let sel = selectedBandIndex, sel >= s.bands.count {
                selectedBandIndex = s.bands.isEmpty ? nil : s.bands.count - 1
            }
        }
        if let list = snap.p?.presets { presets = list }
        if let ap = snap.a?.apps { apps = ap }
        if let outs = snap.o?.outputs { outputs = outs }
        if let dp = snap.d?.device_profiles { deviceProfiles = dp }
        if let cs = snap.c?.corrections { corrections = cs }
        if let lib = snap.c?.library { library = lib }
    }

    // MARK: Editing

    func beginUndoGroup() {
        undoStack.append(settings)
        if undoStack.count > 100 { undoStack.removeFirst() }
        redoStack.removeAll()
    }

    func mutate(_ block: (inout EqSettings) -> Void, recordUndo: Bool = true) {
        if recordUndo { beginUndoGroup() }
        block(&settings)
        lastLocalEdit = Date()
        pushDebounced()
    }

    /// What the daemon should play: applies hold-to-bypass and compare level matching.
    func outgoing(_ s: EqSettings) -> EqSettings {
        var out = s
        if holdBypass {
            out.bypass = true
            return out
        }
        if comparing, levelMatch, let other = compareOther, !s.bypass, !other.bypass {
            let mine = Loudness.estimate(s)
            let target = min(mine, Loudness.estimate(other))
            let offset = target - mine
            if offset < -0.05 {
                let eff = BiquadEval.effectivePreampDb(s, sampleRate: status?.sample_rate ?? 48000)
                out.auto_preamp = false
                out.preamp_db = eff - (s.activeCorrection?.preamp_db ?? 0) + offset
            }
        }
        return out
    }

    func pushImmediate() {
        pushWorkItem?.cancel()
        lastLocalEdit = Date()
        let snapshot = outgoing(settings)
        let transient = snapshot != settings
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.callSet(settings: snapshot, transient: transient)
            Task { @MainActor [weak self] in
                if let r, !r.ok { self?.message = r.error ?? "Could not apply settings" }
            }
        }
    }

    private func pushDebounced() {
        pushWorkItem?.cancel()
        let snapshot = outgoing(settings)
        let transient = snapshot != settings
        let item = DispatchWorkItem { [weak self] in
            let r = SocketClient.callSet(settings: snapshot, transient: transient)
            Task { @MainActor [weak self] in
                if let r, !r.ok { self?.message = r.error ?? "Could not apply settings" }
            }
        }
        pushWorkItem = item
        DispatchQueue.global(qos: .userInitiated).asyncAfter(deadline: .now() + 0.025, execute: item)
    }

    func undo() {
        guard let prev = undoStack.popLast() else { return }
        redoStack.append(settings)
        settings = keepingCorrection(prev)
        pushImmediate()
    }

    func redo() {
        guard let next = redoStack.popLast() else { return }
        undoStack.append(settings)
        settings = keepingCorrection(next)
        pushImmediate()
    }

    private func keepingCorrection(_ s: EqSettings) -> EqSettings {
        var out = s
        out.correction = settings.correction
        return out
    }

    func setEnabled(_ on: Bool) {
        mutate { $0.bypass = !on }
    }

    func setHoldBypass(_ on: Bool) {
        guard holdBypass != on else { return }
        holdBypass = on
        pushImmediate()
    }

    // MARK: Compare

    func setComparing(_ on: Bool) {
        if on {
            compareOther = settings
            compareIsB = false
            comparing = true
        } else {
            comparing = false
            compareOther = nil
            compareIsB = false
        }
        pushImmediate()
    }

    func selectCompareSlot(b: Bool) {
        guard comparing, b != compareIsB, var other = compareOther else { return }
        other.correction = settings.correction
        compareOther = settings
        settings = other
        compareIsB = b
        pushImmediate()
    }

    func copyCurrentToOtherSlot() {
        guard comparing else { return }
        compareOther = settings
        pushImmediate()
    }

    /// Ends compare and hold-to-bypass so the daemon keeps the real settings, not the level-matched ones.
    func endTransientModes(sync: Bool) {
        guard comparing || holdBypass else { return }
        comparing = false
        compareOther = nil
        compareIsB = false
        holdBypass = false
        if sync {
            _ = SocketClient.callSet(settings: settings)
        } else {
            pushImmediate()
        }
    }

    func setLevelMatch(_ on: Bool) {
        levelMatch = on
        pushImmediate()
    }

    // MARK: Presets

    func resetToFlat() {
        beginUndoGroup()
        let corr = settings.correction
        settings = EqSettings.graphic10Flat()
        settings.correction = corr
        settings.auto_preamp = true
        selectedBandIndex = 0
        pushImmediate()
    }

    func loadPreset(_ name: String, scope: String = "all") {
        lastLocalEdit = Date()
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "load_preset", "name": name, "scope": scope])
            Task { @MainActor [weak self] in
                guard let self else { return }
                if let r, !r.ok {
                    self.message = r.error ?? "Could not load \(name)"
                } else if let s = r?.settings {
                    self.beginUndoGroup()
                    self.settings = s
                    self.selectedBandIndex = s.bands.isEmpty ? nil : 0
                    if self.comparing { self.pushImmediate() }
                }
            }
        }
    }

    func savePreset(_ name: String) {
        let plain = settings
        let heard = outgoing(settings)
        let needsRestore = plain != heard
        DispatchQueue.global(qos: .userInitiated).async {
            if needsRestore { _ = SocketClient.callSet(settings: plain) }
            let r = SocketClient.call(["cmd": "save_preset", "name": name])
            if needsRestore { _ = SocketClient.callSet(settings: heard, transient: true) }
            let list = SocketClient.call(["cmd": "list_presets"])
            Task { @MainActor [weak self] in
                guard let self else { return }
                if let r, !r.ok {
                    self.message = r.error ?? "Could not save preset"
                } else if let p = list?.presets {
                    self.presets = p
                }
            }
        }
    }

    func deletePreset(_ name: String) {
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "delete_preset", "name": name])
            let list = SocketClient.call(["cmd": "list_presets"])
            Task { @MainActor [weak self] in
                guard let self else { return }
                if let r, !r.ok {
                    self.message = r.error ?? "Could not delete preset"
                } else if let p = list?.presets {
                    self.presets = p
                }
            }
        }
    }

    var userPresets: [String] { presets.filter { !BuiltinPresets.all.contains($0) } }

    // MARK: Outputs and corrections

    func setOutput(_ uid: String) {
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "set_output", "uid": uid])
            let outs = SocketClient.call(["cmd": "list_outputs"])
            Task { @MainActor [weak self] in
                if let r, !r.ok { self?.message = r.error ?? "Could not switch output" }
                if let o = outs?.outputs { self?.outputs = o }
            }
        }
    }

    func setDeviceProfile(uid: String, preset: String?) {
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "set_device_profile", "uid": uid, "preset": preset as Any])
            Task { @MainActor [weak self] in
                if let dp = r?.device_profiles { self?.deviceProfiles = dp }
                if let r, !r.ok { self?.message = r.error ?? "Could not save" }
            }
        }
    }

    private func handleCorrectionResponse(_ r: Response?, failure: String) {
        if let r, !r.ok {
            message = r.error ?? failure
            return
        }
        guard let r else {
            message = "eqx is not running"
            return
        }
        if let s = r.settings { settings.correction = s.correction }
        if let cs = r.corrections { corrections = cs }
        if let lib = r.library { library = lib }
    }

    func setCorrection(_ c: Correction?) {
        lastLocalEdit = Date()
        var payload: [String: Any] = ["cmd": "set_correction"]
        if let c, let data = try? JSONEncoder().encode(c), let obj = try? JSONSerialization.jsonObject(with: data) {
            payload["correction"] = obj
        } else {
            payload["correction"] = NSNull()
        }
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(payload)
            Task { @MainActor [weak self] in self?.handleCorrectionResponse(r, failure: "Could not change correction") }
        }
    }

    func useSavedCorrection(_ name: String) {
        guard var c = library[name] else { return }
        c.enabled = true
        settings.correction = c
        setCorrection(c)
    }

    func forgetCorrection(_ name: String) {
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "forget_correction", "name": name])
            Task { @MainActor [weak self] in self?.handleCorrectionResponse(r, failure: "Could not remove saved correction") }
        }
    }

    func setCorrectionEnabled(_ on: Bool) {
        guard var c = settings.correction else { return }
        c.enabled = on
        settings.correction = c
        setCorrection(c)
    }

    func importCorrection(from url: URL) {
        guard let text = try? String(contentsOf: url, encoding: .utf8) else {
            message = "Could not read \(url.lastPathComponent)"
            return
        }
        var name = url.deletingPathExtension().lastPathComponent
        if name.hasSuffix(" ParametricEQ") { name = String(name.dropLast(" ParametricEQ".count)) }
        lastLocalEdit = Date()
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "import_correction", "name": name, "text": text])
            Task { @MainActor [weak self] in self?.handleCorrectionResponse(r, failure: "That file has no filters eqx can read") }
        }
    }

    func searchAutoEq(_ query: String) {
        let q = query.trimmingCharacters(in: .whitespaces)
        guard !q.isEmpty else {
            autoEqHits = []
            return
        }
        autoEqSearching = true
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "auto_eq_search", "query": q], timeoutMs: 15000)
            Task { @MainActor [weak self] in
                self?.autoEqSearching = false
                if let r, !r.ok { self?.message = r.error ?? "Search failed" }
                self?.autoEqHits = r?.autoeq_hits ?? []
            }
        }
    }

    func applyAutoEq(_ hit: AutoEqHit) {
        lastLocalEdit = Date()
        autoEqApplying = hit.path
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "auto_eq_apply", "path": hit.path, "name": hit.name], timeoutMs: 15000)
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.autoEqApplying = nil
                self.handleCorrectionResponse(r, failure: "Could not download that profile")
                if r?.ok == true { self.suggestion = nil }
            }
        }
    }

    private func checkSuggestion(uid: String, name: String) {
        suggestionCheckedFor = uid
        suggestion = nil
        guard !uid.isEmpty, !name.isEmpty, corrections[uid] == nil, !uid.contains("BuiltIn"), !name.localizedCaseInsensitiveContains("MacBook") else { return }
        let queries = HeadphoneNames.queries(for: name)
        guard !queries.isEmpty else { return }
        DispatchQueue.global(qos: .utility).async {
            for q in queries {
                if let r = SocketClient.call(["cmd": "auto_eq_search", "query": q], timeoutMs: 15000), let hit = r.autoeq_hits?.first {
                    Task { @MainActor [weak self] in
                        guard let self, self.suggestionCheckedFor == uid, self.corrections[uid] == nil else { return }
                        self.suggestion = AutoEqSuggestion(outputUid: uid, hit: hit)
                    }
                    return
                }
            }
        }
    }

    func dismissSuggestion() { suggestion = nil }

    // MARK: Apps

    func setAppVolume(key: String, gain: Double) {
        if let idx = apps.firstIndex(where: { $0.key == key }) {
            apps[idx].gain = gain
            apps[idx].controlled = true
        }
        DispatchQueue.global(qos: .userInitiated).async {
            _ = SocketClient.call(["cmd": "set_app_volume", "key": key, "gain": gain])
        }
    }

    func toggleAppMute(_ app: AppInfo) {
        let muted = app.controlled && app.gain == 0.0
        if muted {
            let prev = prevAppGains.removeValue(forKey: app.key) ?? 1.0
            setAppVolume(key: app.key, gain: prev > 0 ? prev : 1.0)
        } else {
            if app.gain > 0 { prevAppGains[app.key] = app.gain }
            setAppVolume(key: app.key, gain: 0)
        }
    }

    func clearApp(key: String) {
        if let idx = apps.firstIndex(where: { $0.key == key }) {
            apps[idx].gain = 1.0
            apps[idx].controlled = false
        }
        DispatchQueue.global(qos: .userInitiated).async {
            _ = SocketClient.call(["cmd": "clear_app", "key": key])
        }
    }

    func icon(for app: AppInfo) -> NSImage {
        if let cached = iconCache[app.key] { return cached }
        var img: NSImage?
        if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: app.key) {
            img = NSWorkspace.shared.icon(forFile: url.path)
        } else if app.pid > 0, let running = NSRunningApplication(processIdentifier: app.pid), let icon = running.icon {
            img = icon
        }
        let resolved = img ?? NSImage(systemSymbolName: "app", accessibilityDescription: nil) ?? NSImage()
        iconCache[app.key] = resolved
        return resolved
    }

    // MARK: Effects

    func loadAudioUnits() {
        guard audioUnits.isEmpty, !audioUnitsLoading else { return }
        audioUnitsLoading = true
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "list_audio_units"], timeoutMs: 8000)
            Task { @MainActor [weak self] in
                self?.audioUnitsLoading = false
                if let items = r?.audio_units { self?.audioUnits = items }
            }
        }
    }

    func addAudioUnit(_ item: AuItem) {
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "add_audio_unit", "subtype": item.subtype, "manufacturer": item.manufacturer], timeoutMs: 5000)
            Task { @MainActor [weak self] in
                guard let self else { return }
                if let r, !r.ok {
                    self.message = r.error ?? "Could not add \(item.name)"
                } else if let s = r?.settings {
                    self.beginUndoGroup()
                    self.settings = s
                }
            }
        }
    }

    func effectIndex(_ kind: EffectKind) -> Int? {
        settings.effects.firstIndex { $0.kind == kind }
    }

    func isEffectOn(_ kind: EffectKind) -> Bool {
        effectIndex(kind).map { settings.effects[$0].isEnabled } ?? false
    }

    func setEffect(_ kind: EffectKind, on: Bool) {
        mutate { s in
            if let i = s.effects.firstIndex(where: { $0.kind == kind }) {
                s.effects[i].isEnabled = on
            } else if on, s.effects.count < 16, let spec = kind.makeDefault() {
                s.effects.append(spec)
            }
        }
    }

    func removeEffect(at idx: Int) {
        mutate { s in if idx < s.effects.count { s.effects.remove(at: idx) } }
    }

    func moveEffect(from idx: Int, by delta: Int) {
        mutate { s in
            let to = idx + delta
            guard idx < s.effects.count, to >= 0, to < s.effects.count else { return }
            s.effects.swapAt(idx, to)
        }
    }

    var startAtLogin = false

    func refreshLogin() {
        DispatchQueue.global(qos: .utility).async {
            let r = SocketClient.call(["cmd": "login_item"])
            Task { @MainActor [weak self] in if let v = r?.login { self?.startAtLogin = v } }
        }
    }

    func setStartAtLogin(_ on: Bool) {
        startAtLogin = on
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "login_item", "on": on], timeoutMs: 5000)
            Task { @MainActor [weak self] in
                if let r, !r.ok { self?.message = r.error ?? "Could not change Start at login" }
                if let v = r?.login { self?.startAtLogin = v }
            }
        }
    }

    func openTerminalEditor() {
        let exe = Bundle.main.executableURL?.deletingLastPathComponent().appendingPathComponent("eqx").path ?? "eqx"
        let dir = URL(fileURLWithPath: NSHomeDirectory()).appendingPathComponent(".config/eqx")
        let script = dir.appendingPathComponent("eqx-tui.command")
        do {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            try "#!/bin/sh\nexec \"\(exe)\" tui\n".write(to: script, atomically: true, encoding: .utf8)
            try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: script.path)
            NSWorkspace.shared.open(script)
        } catch {
            message = "Could not open the terminal editor: \(error.localizedDescription)"
        }
    }

    func quitAll() {
        DispatchQueue.global(qos: .userInitiated).async {
            _ = SocketClient.call(["cmd": "quit"], timeoutMs: 1000)
            DispatchQueue.main.async { NSApp.terminate(nil) }
        }
    }
}

enum Loudness {
    /// Rough perceived-level estimate of the EQ curve (dB), averaged over 100 Hz to 8 kHz on a log scale.
    static func estimate(_ s: EqSettings, sampleRate: Double = 48000) -> Double {
        if s.bypass { return 0 }
        let bands = s.processingBands
        let pre = BiquadEval.effectivePreampDb(s, sampleRate: sampleRate)
        var sum = 0.0
        let n = 48
        for i in 0..<n {
            let f = 100 * pow(80.0, Double(i) / Double(n - 1))
            sum += bands.reduce(0) { $0 + BiquadEval.magnitudeDb(band: $1, freq: f, sampleRate: sampleRate) }
        }
        return pre + sum / Double(n)
    }
}

enum HeadphoneNames {
    /// Search queries to try for an output device name, most specific first.
    static func queries(for deviceName: String) -> [String] {
        var name = deviceName
        if let r = name.range(of: " by ", options: .caseInsensitive) {
            let brand = name[r.upperBound...].trimmingCharacters(in: .whitespaces)
            name = brand + " " + name[..<r.lowerBound]
        }
        let drop: Set<String> = ["the", "my", "headphones", "headset", "earbuds", "wireless", "bluetooth", "external", "speakers", "speaker", "output", "audio", "stereo"]
        var words = name
            .replacingOccurrences(of: "’s", with: "")
            .replacingOccurrences(of: "'s", with: "")
            .components(separatedBy: CharacterSet.alphanumerics.inverted)
            .filter { !$0.isEmpty && !drop.contains($0.lowercased()) }
        guard !words.isEmpty else { return [] }
        if words.count == 1, words[0].count < 3 { return [] }
        var out: [String] = []
        while !words.isEmpty {
            out.append(words.joined(separator: " "))
            if words.count <= 2 { break }
            words.removeLast()
        }
        return out
    }
}

enum BuiltinPresets {
    static let sounds = ["Flat", "Bass boost", "Treble boost", "Vocal", "Warm", "V-shape", "Electronic", "Acoustic", "Podcast - speech", "Loudness", "Basic - bass mids treble", "Laptop speakers"]
    static let withEffects = ["Bass enhancer", "Bass boost with enhancer", "Night - quiet loud parts", "Headphones - crossfeed", "Headphones - room", "Spatial - widen", "Spatial - widen and room"]
    static var all: [String] { sounds + withEffects }

    static func describe(_ name: String) -> String? {
        switch name {
        case "Flat": return "No change"
        case "Bass boost": return "More low end"
        case "Treble boost": return "More detail and air"
        case "Vocal": return "Voices forward"
        case "Warm": return "Softer, darker top"
        case "V-shape": return "Bass and treble up"
        case "Electronic": return "Punchy lows, crisp highs"
        case "Acoustic": return "Natural mids"
        case "Podcast - speech": return "Clear dialogue"
        case "Loudness": return "Fuller at low volume"
        case "Basic - bass mids treble": return "Three-band starting point"
        case "Laptop speakers": return "Less boxy, more bass"
        case "Bass enhancer": return "Fuller bass on small speakers"
        case "Bass boost with enhancer": return "Maximum low end"
        case "Night - quiet loud parts": return "Even volume for late night"
        case "Headphones - crossfeed": return "Less fatiguing on headphones"
        case "Headphones - room": return "Like speakers in a room"
        case "Spatial - widen": return "Wider stereo"
        case "Spatial - widen and room": return "Wide with room ambience"
        default: return nil
        }
    }
}
