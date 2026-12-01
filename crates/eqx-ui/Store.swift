import AppKit
import Foundation
import Observation

@MainActor
@Observable
final class EqxStore {
    var settings = EqSettings()
    var status: Status? = nil
    var presets: [String] = []
    var apps: [AppInfo] = []
    var outputs: [OutputItem] = []
    var audioUnits: [AuItem] = []
    var audioUnitsLoading = false
    var deviceProfiles: [String: String] = [:]
    var autoEqHits: [AutoEqHit] = []
    var autoEqSearching = false

    var selectedBandIndex: Int? = 0
    var keepEffectsOnPresetLoad = false
    var abBackup: EqSettings? = nil
    var abIsB = false
    var undoStack: [EqSettings] = []
    var redoStack: [EqSettings] = []
    var message: String = ""

    // Peak hold & clip latch
    var peakInL: Double = -90.0
    var peakInR: Double = -90.0
    var peakOutL: Double = -90.0
    var peakOutR: Double = -90.0
    var clipL = false
    var clipR = false

    // Visualizer & studio UI state
    var spectrumPeaks: [Float] = []
    var visualizerStyle: VisualizerStyle = .smoothSpline
    var visualizerAgc: Bool = true
    var showBandsDrawer: Bool = false

    private var prevAppGains: [String: Double] = [:]
    private var iconCache: [String: NSImage] = [:]
    private var subscription: SocketClient.Subscription?
    private var pushWorkItem: DispatchWorkItem?
    private var refreshTimer: Timer?
    private var lastLocalEdit = Date.distantPast
    private var lastPeakUpdate = Date()

    func start() {
        refreshAll()
        let sub = SocketClient.Subscription()
        subscription = sub
        sub.start { [weak self] st in
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.status = st
                if let st {
                    self.updatePeaks(st)
                }
            }
        }
        refreshTimer = Timer.scheduledTimer(withTimeInterval: 1.5, repeats: true) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.refreshMetadata()
            }
        }
    }

    func stop() {
        subscription?.stop()
        subscription = nil
        refreshTimer?.invalidate()
        refreshTimer = nil
    }

    private func updatePeaks(_ s: Status) {
        let now = Date()
        let dt = now.timeIntervalSince(lastPeakUpdate)
        lastPeakUpdate = now
        let decay = dt * 12.0
        func toDb(_ v: Double) -> Double { v <= 1e-7 ? -90.0 : 20.0 * log10(v) }
        peakInL = max(toDb(max(s.in_l_peak, s.in_l_rms)), peakInL - decay)
        peakInR = max(toDb(max(s.in_r_peak, s.in_r_rms)), peakInR - decay)
        peakOutL = max(toDb(max(s.out_l_peak, s.out_l_rms)), peakOutL - decay)
        peakOutR = max(toDb(max(s.out_r_peak, s.out_r_rms)), peakOutR - decay)
        if s.out_l_peak >= 0.999 { clipL = true }
        if s.out_r_peak >= 0.999 { clipR = true }

        if s.spectrum.isEmpty {
            if !spectrumPeaks.isEmpty { spectrumPeaks.removeAll() }
        } else if spectrumPeaks.count != s.spectrum.count {
            spectrumPeaks = s.spectrum
        } else {
            let specDecay = Float(dt * 18.0)
            for i in 0..<s.spectrum.count {
                spectrumPeaks[i] = max(s.spectrum[i], spectrumPeaks[i] - specDecay)
            }
        }
    }

    func clearClip() {
        clipL = false
        clipR = false
    }

    func refreshAll() {
        DispatchQueue.global(qos: .userInitiated).async {
            let g = SocketClient.call(["cmd": "get"])
            let p = SocketClient.call(["cmd": "list_presets"])
            let o = SocketClient.call(["cmd": "list_outputs"])
            let a = SocketClient.call(["cmd": "list_apps"])
            let d = SocketClient.call(["cmd": "list_device_profiles"])
            Task { @MainActor [weak self] in
                guard let self else { return }
                if let s = g?.settings { self.settings = s }
                if let list = p?.presets { self.presets = list }
                if let outs = o?.outputs { self.outputs = outs }
                if let ap = a?.apps { self.apps = ap }
                if let dp = d?.device_profiles { self.deviceProfiles = dp }
            }
        }
    }

    func refreshMetadata() {
        let shouldSyncSettings = Date().timeIntervalSince(lastLocalEdit) > 1.2
        DispatchQueue.global(qos: .utility).async {
            let g = shouldSyncSettings ? SocketClient.call(["cmd": "get"]) : nil
            let p = SocketClient.call(["cmd": "list_presets"])
            let a = SocketClient.call(["cmd": "list_apps"])
            let o = SocketClient.call(["cmd": "list_outputs"])
            let d = SocketClient.call(["cmd": "list_device_profiles"])
            Task { @MainActor [weak self] in
                guard let self else { return }
                if let s = g?.settings, Date().timeIntervalSince(self.lastLocalEdit) > 1.2, s != self.settings {
                    self.settings = s
                    if let sel = self.selectedBandIndex, sel >= s.bands.count {
                        self.selectedBandIndex = s.bands.isEmpty ? nil : s.bands.count - 1
                    }
                }
                if let list = p?.presets { self.presets = list }
                if let ap = a?.apps { self.apps = ap }
                if let outs = o?.outputs { self.outputs = outs }
                if let dp = d?.device_profiles { self.deviceProfiles = dp }
            }
        }
    }

    func beginUndoGroup() {
        undoStack.append(settings)
        if undoStack.count > 50 { undoStack.removeFirst() }
        redoStack.removeAll()
    }

    func mutate(_ block: (inout EqSettings) -> Void, recordUndo: Bool = true) {
        if recordUndo {
            beginUndoGroup()
        }
        block(&settings)
        lastLocalEdit = Date()
        pushDebounced()
    }

    func pushImmediate() {
        pushWorkItem?.cancel()
        lastLocalEdit = Date()
        let snapshot = settings
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.callSet(settings: snapshot)
            Task { @MainActor [weak self] in
                if let r, !r.ok { self?.message = r.error ?? "Failed to apply settings" }
            }
        }
    }

    private func pushDebounced() {
        pushWorkItem?.cancel()
        let snapshot = settings
        let item = DispatchWorkItem { [weak self] in
            let r = SocketClient.callSet(settings: snapshot)
            Task { @MainActor [weak self] in
                if let r, !r.ok { self?.message = r.error ?? "Failed to apply settings" }
            }
        }
        pushWorkItem = item
        DispatchQueue.global(qos: .userInitiated).asyncAfter(deadline: .now() + 0.025, execute: item)
    }

    func undo() {
        guard let prev = undoStack.popLast() else { return }
        redoStack.append(settings)
        settings = prev
        pushImmediate()
    }

    func redo() {
        guard let next = redoStack.popLast() else { return }
        undoStack.append(settings)
        settings = next
        pushImmediate()
    }

    func toggleAB() {
        let other = abBackup ?? settings
        abBackup = settings
        settings = other
        abIsB.toggle()
        pushImmediate()
    }

    func copyToOtherABSlot() {
        abBackup = settings
    }

    func resetToFlat() {
        beginUndoGroup()
        settings = EqSettings.graphic10Flat()
        selectedBandIndex = 0
        pushImmediate()
    }

    func loadPreset(_ name: String, scope: String? = nil) {
        let resolvedScope = scope ?? (keepEffectsOnPresetLoad ? "eq_only" : "all")
        lastLocalEdit = Date()
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "load_preset", "name": name, "scope": resolvedScope])
            Task { @MainActor [weak self] in
                guard let self else { return }
                if let r, !r.ok {
                    self.message = r.error ?? "Failed to load preset"
                } else if let s = r?.settings {
                    self.beginUndoGroup()
                    self.settings = s
                    self.selectedBandIndex = s.bands.isEmpty ? nil : 0
                }
            }
        }
    }

    func savePreset(_ name: String) {
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "save_preset", "name": name])
            let list = SocketClient.call(["cmd": "list_presets"])
            Task { @MainActor [weak self] in
                guard let self else { return }
                if let r, !r.ok {
                    self.message = r.error ?? "Failed to save preset"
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
                    self.message = r.error ?? "Cannot delete preset"
                } else if let p = list?.presets {
                    self.presets = p
                }
            }
        }
    }

    func setOutput(_ uid: String) {
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "set_output", "uid": uid])
            let outs = SocketClient.call(["cmd": "list_outputs"])
            Task { @MainActor [weak self] in
                if let r, !r.ok { self?.message = r.error ?? "Failed to switch output" }
                if let o = outs?.outputs { self?.outputs = o }
            }
        }
    }

    func setDeviceProfile(uid: String, preset: String?) {
        DispatchQueue.global(qos: .userInitiated).async {
            let payload: [String: Any] = ["cmd": "set_device_profile", "uid": uid, "preset": preset as Any]
            let r = SocketClient.call(payload)
            Task { @MainActor [weak self] in
                if let dp = r?.device_profiles { self?.deviceProfiles = dp }
            }
        }
    }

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
        let isMuted = app.controlled && app.gain == 0.0
        let target: Double
        if isMuted {
            let prev = prevAppGains.removeValue(forKey: app.key) ?? 1.0
            target = prev > 0.0 ? prev : 1.0
        } else {
            if app.gain > 0.0 {
                prevAppGains[app.key] = app.gain
            }
            target = 0.0
        }
        setAppVolume(key: app.key, gain: target)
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

    func loadAudioUnits() {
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
                    self.message = r.error ?? "Failed to add AudioUnit"
                } else if let s = r?.settings {
                    self.beginUndoGroup()
                    self.settings = s
                }
            }
        }
    }

    func searchAutoEq(_ query: String) {
        autoEqSearching = true
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "auto_eq_search", "query": query], timeoutMs: 10000)
            Task { @MainActor [weak self] in
                self?.autoEqSearching = false
                if let r, !r.ok { self?.message = r.error ?? "AutoEQ search failed" }
                if let hits = r?.autoeq_hits { self?.autoEqHits = hits }
            }
        }
    }

    func applyAutoEq(_ hit: AutoEqHit) {
        lastLocalEdit = Date()
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "auto_eq_apply", "path": hit.path, "name": hit.name], timeoutMs: 10000)
            Task { @MainActor [weak self] in
                guard let self else { return }
                if let r, !r.ok {
                    self.message = r.error ?? "AutoEQ apply failed"
                } else if let s = r?.settings {
                    self.beginUndoGroup()
                    self.settings = s
                    self.selectedBandIndex = s.bands.isEmpty ? nil : 0
                }
            }
        }
    }

    func applyAndBindAutoEq(_ hit: AutoEqHit) {
        lastLocalEdit = Date()
        let outUid = outputs.first(where: { $0.is_default })?.uid ?? ""
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "auto_eq_apply", "path": hit.path, "name": hit.name], timeoutMs: 10000)
            guard let r, r.ok, let s = r.settings else {
                Task { @MainActor [weak self] in
                    self?.message = r?.error ?? "AutoEQ apply failed"
                }
                return
            }
            let sr = SocketClient.call(["cmd": "save_preset", "name": hit.name])
            var dp: [String: String]? = nil
            if !outUid.isEmpty {
                dp = SocketClient.call(["cmd": "set_device_profile", "uid": outUid, "preset": hit.name])?.device_profiles
            }
            let list = SocketClient.call(["cmd": "list_presets"])?.presets
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.beginUndoGroup()
                self.settings = s
                self.selectedBandIndex = s.bands.isEmpty ? nil : 0
                if let list { self.presets = list }
                if let dp { self.deviceProfiles = dp }
                if let sr, !sr.ok {
                    self.message = sr.error ?? "Applied AutoEQ, but failed to save preset"
                } else if !outUid.isEmpty {
                    self.message = "Applied & bound '\(hit.name)' to active output"
                }
            }
        }
    }

    func toggleBuiltinEffect(spec: EffectSpec) {
        mutate { s in
            if let idx = s.effects.firstIndex(where: { $0.displayName == spec.displayName }) {
                s.effects[idx].isEnabled.toggle()
            } else if s.effects.count < 16 {
                s.effects.append(spec)
            }
        }
    }

    func isBuiltinEffectActive(_ name: String) -> Bool {
        settings.effects.contains { $0.displayName == name && $0.isEnabled }
    }

    func icon(for app: AppInfo) -> NSImage {
        if let cached = iconCache[app.key] { return cached }
        var img: NSImage?
        if app.pid > 0, let running = NSRunningApplication(processIdentifier: app.pid), let icon = running.icon {
            img = icon
        } else if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: app.key) {
            img = NSWorkspace.shared.icon(forFile: url.path)
        }
        let resolved = img ?? NSImage(systemSymbolName: "app.fill", accessibilityDescription: nil) ?? NSImage()
        iconCache[app.key] = resolved
        return resolved
    }
}
