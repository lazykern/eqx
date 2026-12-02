import AppKit
import Foundation
import Observation
import SwiftUI
import UniformTypeIdentifiers

struct TypeSwitchFeedback: Equatable, Identifiable {
    let id = UUID()
    let message: String
    let canUndo: Bool
}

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
    var eqPresets: [String] = []
    private var eqPresetInfo: [String: EqPresetInfo]?
    private var eqPresetEdited = false
    private var fxPresetEdited = false
    var fxPresets: [String] = []
    var eqMenubarPresets: [String] = []
    var fxMenubarPresets: [String] = []
    var eqUserOrder: [String] = []
    var fxUserOrder: [String] = []
    var apps: [AppInfo] = []
    var outputs: [OutputItem] = []
    var deviceProfiles: [String: String] = [:]
    var deviceFxProfiles: [String: String] = [:]
    var corrections: [String: Correction] = [:]
    var library: [String: Correction] = [:]
    var savedCorrections: [Correction] { library.values.sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending } }
    var onlineSource: String = "autoeq"
    var autoEqHits: [AutoEqHit] = []
    var autoEqSearching = false
    var autoEqApplying: String? = nil
    var autoEqDownloadingIr: String? = nil
    var suggestion: AutoEqSuggestion? = nil
    private var suggestionCheckedFor: String = ""

    var selectedBandIndex: Int? = 0
    var undoStack: [EqSnapshot] = []
    var redoStack: [EqSnapshot] = []
    var typeFeedback: TypeSwitchFeedback? = nil
    var message: String = ""

    /// The daemon protocol this app speaks; a different (or missing) number asks for a restart.
    static let expectedProto: UInt32 = 5
    /// The active EQ type and every type's bands and preamps, as the daemon reports them.
    var eqType: EqType = .graphic10
    var eqSlots = EqSlots()
    var eqPreamps = EqPreamps()
    var eqPreset: String? = nil
    var fxPreset: String? = nil
    var graphicCompensated = false
    var graphicGains: [Double] = []
    /// Live-adjusted compensated gains so the graph responds smoothly during continuous slider drags
    /// before the daemon's next status frame arrives.
    var effectiveGraphicGains: [Double] {
        let bands = settings.bands
        guard graphicGains.count == bands.count else { return graphicGains }
        guard let daemonBands = daemonSettings?.bands, daemonBands.count == bands.count else {
            return graphicGains
        }
        return zip(graphicGains, zip(bands, daemonBands)).map { g, pair in
            g + (pair.0.gain_db - pair.1.gain_db)
        }
    }
    private(set) var daemonProto: UInt32 = EqxStore.expectedProto
    private var lastGraphic: EqType = .graphic10
    private var pendingEq: EqSnapshot? = nil

    /// True when the running daemon speaks another protocol than this app, i.e. one was updated.
    var versionSkew: Bool { connected && daemonProto != Self.expectedProto }
    var supportsEqTypes: Bool { daemonProto >= 2 }
    var supportsPresetKinds: Bool { daemonProto >= 3 }
    var supportsPresetOrder: Bool { daemonProto >= 4 }
    var canToggleProcessingStages: Bool { connected && daemonProto >= 5 }
    var resetActiveEqLabel: String { "Reset \(eqType.label)" }

    /// Hold, compare and level matching live in the daemon; these mirror its pushed state.
    var comparing = false
    var compareIsB = false
    var levelMatch = true
    var compareTrimDb: Double?
    var holdBypass = false
    private var holdPressed = false
    private var activePresetName = ""

    var engine = EngineHealth()
    var callsBypass = true
    var calls: [CallApp] = []
    var deviceBypass = false
    var deviceOff: Set<String> = []
    var fallbackPreset: String? = nil
    var fallbackFxPreset: String? = nil

    var peakOutL: Double = -90.0
    var peakOutR: Double = -90.0
    var clipL = false
    var clipR = false
    var spectrumPeaks: [Float] = []
    var spectrumPeakHold: [Float] = []
    var masterVolumeDb: Double = 0.0
    var hwVolume: Bool = true
    var activeAppSound: String? = nil
    var appSounds: [AppSound] = []
    var loudness: LoudnessReading? = nil

    private var prevAppGains: [String: Double] = [:]
    private var iconCache: [String: NSImage] = [:]
    private var lastPeakUpdate = Date()

    private var events: SocketClient.Subscription?
    private var meters: SocketClient.Subscription?
    private var eventsGen = 0
    private var metersGen = 0
    private var awaitingFullState = true
    private var listTimer: Timer?
    private var listsLoading = false
    private var lastOutputUid = ""

    // Write pipeline: one request in flight at a time, so each `set` carries the rev of the previous reply.
    private struct Op {
        let make: @MainActor () -> [String: Any]?
        let done: @MainActor (Response?) -> Void
        var isSet = false
    }
    private var ops: [Op] = []
    private var inFlight = false
    private var dirty = false
    private var setQueued = false
    private var sendTimer: DispatchWorkItem?
    private var epoch = 0
    private var rev: UInt64 = 0
    private struct EqAdopt {
        var type: String?
        var slots: EqSlots?
        var preamps: EqPreamps?
        var eqPreset: String?
        var fxPreset: String?
        var hasPresets = false
        var eqPresetEdited: Bool?
        var fxPresetEdited: Bool?
        var graphicCompensated: Bool?
        var graphicGains: [Double]?
        var proto: UInt32?
    }

    private var daemonSettings: EqSettings? = nil
    private var stash: (rev: UInt64, settings: EqSettings, eq: EqAdopt)? = nil
    private let opQueue = DispatchQueue(label: "eqx.ops", qos: .userInitiated)

    private var appVolumes: [String: Double]? = nil
    private var appWrites = 0
    private var appAckRev: UInt64 = 0
    private var appStash: (rev: UInt64, volumes: [String: Double])? = nil
    private let appQueue = DispatchQueue(label: "eqx.apps", qos: .userInitiated)

    var activePreset: String { eqPreset ?? (activePresetName.isEmpty ? "Custom" : activePresetName) }
    var eqPresetLabel: String {
        guard connected else { return "None" }
        guard let eqPreset else { return "Custom" }
        return eqPresetEdited ? "\(eqPreset) *" : eqPreset
    }
    var fxPresetLabel: String {
        guard connected else { return "None" }
        guard let fxPreset else { return "Custom" }
        return fxPresetEdited ? "\(fxPreset) *" : fxPreset
    }
    var currentEqTypeLabel: String { eqType.label }

    func isPresetEdited(_ kind: PresetKind) -> Bool {
        kind == .fx ? (fxPreset != nil && fxPresetEdited) : (eqPreset != nil && eqPresetEdited)
    }

    var isEqPlaying: Bool { connected && !settings.bypass && !deviceBypass && !settings.eq_bypass }

    var eqOffReason: String {
        if !connected { return "eqx isn't running" }
        if deviceBypass { return "eqx is off for this output" }
        if settings.bypass { return "eqx is off" }
        if settings.eq_bypass { return "EQ is off" }
        return ""
    }

    func isEqTypeFlat(_ t: EqType) -> Bool {
        let bands = t == eqType ? settings.bands : eqSlots[t]
        if t == .parametric {
            return !bands.contains { b in
                b.enabled && (abs(b.gain_db) >= 0.05 || b.kind == .LowPass || b.kind == .HighPass || b.kind == .Notch)
            }
        }
        return bands.allSatisfy { abs($0.gain_db) < 0.05 }
    }

    var canUndo: Bool { !undoStack.isEmpty }
    var canRedo: Bool { !redoStack.isEmpty }
    var undoActionName: String? {
        guard let label = undoStack.last?.label, !label.isEmpty else { return nil }
        return label
    }
    var redoActionName: String? {
        guard let label = redoStack.last?.label, !label.isEmpty else { return nil }
        return label
    }

    func currentPresetName(for kind: PresetKind) -> String? {
        kind == .fx ? (fxPresetEdited ? nil : fxPreset) : (eqPresetEdited ? nil : eqPreset)
    }

    func presetLabel(for kind: PresetKind) -> String {
        kind == .fx ? fxPresetLabel : eqPresetLabel
    }

    func presetsList(for kind: PresetKind) -> [String] {
        kind == .fx ? fxPresets : eqPresets
    }

    func userPresetsList(for kind: PresetKind) -> [String] {
        let base = kind == .fx ? userFxPresets : userEqPresets
        let savedOrder = kind == .fx ? fxUserOrder : eqUserOrder
        let baseSet = Set(base)
        var out = savedOrder.filter { baseSet.contains($0) }
        for n in base where !out.contains(n) {
            out.append(n)
        }
        return out
    }

    func builtinPresetsList(for kind: PresetKind) -> [String] {
        if kind == .eq, eqPresetInfo != nil {
            return sortedEqPresets(eqPresets.filter { !isUserPreset($0, kind: .eq) })
        }
        let builtins = kind == .fx ? BuiltinPresets.fxBuiltins : BuiltinPresets.eqBuiltins
        let available = Set(presetsList(for: kind))
        let filtered = builtins.filter { available.contains($0) }
        return kind == .fx ? filtered : sortedEqPresets(filtered)
    }

    struct PresetGroup: Identifiable {
        var id: String
        var names: [String]
        var showsNote: Bool = false
    }

    func presetLoadGroups(for kind: PresetKind) -> [PresetGroup] {
        let yours = userPresetsList(for: kind)
        let builtins = builtinPresetsList(for: kind)
        if kind == .fx {
            return [
                PresetGroup(id: "Yours", names: yours, showsNote: true),
                PresetGroup(id: "Built in", names: builtins, showsNote: true),
            ].filter { !$0.names.isEmpty }
        }
        func here(_ name: String) -> Bool { presetSwitchType(name, kind: .eq) == nil }
        var groups: [PresetGroup] = [
            PresetGroup(id: "Yours", names: yours.filter(here), showsNote: false),
            PresetGroup(id: "Built in", names: builtins.filter(here), showsNote: false),
        ]
        let other = (yours + builtins).filter { !here($0) }
        for type in EqType.pickerOrder {
            let matching = other.filter { presetSwitchType($0, kind: .eq) == type }
            if !matching.isEmpty {
                groups.append(PresetGroup(id: "\(type.label) (switches mode)", names: matching, showsNote: false))
            }
        }
        return groups.filter { !$0.names.isEmpty }
    }

    func sortedEqPresets(_ names: [String]) -> [String] {
        let order = EqType.pickerOrder
        return names.enumerated().sorted { a, b in
            let ra = eqPresetType(a.element).flatMap { order.firstIndex(of: $0) } ?? order.count
            let rb = eqPresetType(b.element).flatMap { order.firstIndex(of: $0) } ?? order.count
            return ra != rb ? ra < rb : a.offset < b.offset
        }.map(\.element)
    }

    func isUserPreset(_ name: String, kind: PresetKind) -> Bool {
        if kind == .eq, let info = eqPresetInfo { return info[name]?.builtin != true }
        let builtins = kind == .fx ? BuiltinPresets.fxBuiltins : BuiltinPresets.eqBuiltins
        return !builtins.contains(name)
    }

    func menubarPresets(for kind: PresetKind) -> [String] {
        let raw = supportsPresetOrder
            ? (kind == .fx ? fxMenubarPresets : eqMenubarPresets)
            : PinnedPresets.pinned(kind: kind)
        let available = Set(presetsList(for: kind))
        var out: [String] = []
        for n in raw where available.contains(n) && !out.contains(n) {
            out.append(n)
        }
        return out
    }

    func isInMenubar(_ name: String, kind: PresetKind) -> Bool {
        menubarPresets(for: kind).contains(name)
    }

    var pinRevision = 0
    func toggleMenubarPreset(_ name: String, kind: PresetKind) {
        let adding = !isInMenubar(name, kind: kind)
        beginUndoGroup(label: adding ? "Show \(name) in menu bar" : "Remove \(name) from menu bar")
        var list = menubarPresets(for: kind)
        if let i = list.firstIndex(of: name) {
            list.remove(at: i)
        } else {
            list.append(name)
        }
        setLocalMenubar(list, kind: kind)
        if supportsPresetOrder {
            sendPresetOrder(kind: kind, menubar: list, userOrder: nil)
        }
    }

    func togglePin(_ name: String, kind: PresetKind) {
        toggleMenubarPreset(name, kind: kind)
    }

    func moveMenubarPreset(kind: PresetKind, from: Int, to: Int) {
        var list = menubarPresets(for: kind)
        guard list.indices.contains(from), list.indices.contains(to), from != to else { return }
        beginUndoGroup(label: "Reorder menu bar presets")
        let moved = list.remove(at: from)
        list.insert(moved, at: to)
        setLocalMenubar(list, kind: kind)
        if supportsPresetOrder {
            sendPresetOrder(kind: kind, menubar: list, userOrder: nil)
        }
    }

    func moveMenubarPresets(kind: PresetKind, fromOffsets: IndexSet, toOffset: Int) {
        guard let from = fromOffsets.first else { return }
        let dest = toOffset > from ? toOffset - 1 : toOffset
        moveMenubarPreset(kind: kind, from: from, to: dest)
    }

    func moveUserPreset(kind: PresetKind, from: Int, to: Int) {
        var list = userPresetsList(for: kind)
        guard list.indices.contains(from), list.indices.contains(to), from != to else { return }
        beginUndoGroup(label: "Reorder your presets")
        let moved = list.remove(at: from)
        list.insert(moved, at: to)
        if kind == .fx { fxUserOrder = list } else { eqUserOrder = list }
        if supportsPresetOrder {
            sendPresetOrder(kind: kind, menubar: nil, userOrder: list)
        }
    }

    func moveUserPresets(kind: PresetKind, fromOffsets: IndexSet, toOffset: Int) {
        guard let from = fromOffsets.first else { return }
        let dest = toOffset > from ? toOffset - 1 : toOffset
        moveUserPreset(kind: kind, from: from, to: dest)
    }

    private func setLocalMenubar(_ list: [String], kind: PresetKind) {
        if kind == .fx { fxMenubarPresets = list } else { eqMenubarPresets = list }
        PinnedPresets.set(list, kind: kind)
        pinRevision &+= 1
    }

    private func sendPresetOrder(kind: PresetKind, menubar: [String]?, userOrder: [String]?) {
        var payload: [String: Any] = ["cmd": "set_preset_order", "kind": kind.rawValue]
        if let menubar { payload["menubar"] = menubar }
        if let userOrder { payload["user_order"] = userOrder }
        enqueue(payload) { [weak self] r in
            guard let self else { return }
            self.clientMessage(r, "Could not update preset order")
            if let r, r.ok {
                self.adoptPresetResponse(r)
            }
        }
    }

    var currentOutput: OutputItem? { outputs.first(where: { $0.is_default }) }

    var currentOutputName: String {
        if let s = status, !s.output_name.isEmpty { return s.output_name }
        return currentOutput?.name ?? "No output"
    }

    var currentOutputUid: String { status?.output_uid.isEmpty == false ? status!.output_uid : (currentOutput?.uid ?? "") }
    var sampleRate: Double { status?.sample_rate ?? 48_000 }

    /// Manual `preamp_db`, or the auto-computed headroom when Auto is on.
    var displayedPreampDb: Double {
        settings.auto_preamp
            ? BiquadEval.effectivePreampDb(settings, sampleRate: sampleRate)
            : settings.preamp_db
    }

    var sampleRateKhzLabel: String {
        let khz = sampleRate / 1000.0
        if abs(khz - khz.rounded()) < 0.05 {
            return "\(Int(khz.rounded())) kHz"
        }
        return String(format: "%.1f kHz", khz)
    }

    /// True while a window or the menu is visible: meters, spectrum and the apps/outputs lists update.
    var isLive: Bool { meters != nil }

    var notices: [StatusNotice] {
        StatusNotice.all(connected: connected, engine: engine, deviceBypass: deviceBypass, calls: calls, versionSkew: versionSkew)
    }

    /// The editor shows offline as a whole page, so its banner carries only engine problems.
    var editorBanners: [StatusNotice] { notices.filter { $0.kind == .problem && $0.id != "offline" } }

    var sidebarNotes: [StatusNotice] { notices.filter { $0.kind == .quiet } }

    /// Dimmed whenever audio is not being processed, including engine problems and an output that is off.
    var menuBarIcon: (dimmed: Bool, description: String) {
        guard connected else { return (true, "eqx not running") }
        if settings.bypass || holdBypass { return (true, "eqx off") }
        if engine.state == .no_permission || engine.state == .error { return (true, "eqx needs attention") }
        if deviceBypass { return (true, "eqx off for this output") }
        return (false, "eqx on")
    }

    var powerLabel: String { connected ? (settings.bypass ? "eqx off" : "eqx on") : "offline" }

    func perform(_ action: StatusNotice.Action) {
        switch action {
        case .openPrivacySettings: Self.openPrivacySettings()
        case .startDaemon: DaemonLauncher.start(store: self)
        case .restartDaemon: DaemonLauncher.restart(store: self)
        }
    }

    static func openPrivacySettings() {
        for s in ["x-apple.systempreferences:com.apple.preference.security?Privacy_AudioCapture", "x-apple.systempreferences:com.apple.preference.security?Privacy"] {
            if let u = URL(string: s), NSWorkspace.shared.open(u) { return }
        }
    }

    private var busy: Bool { dirty || setQueued || inFlight || !ops.isEmpty }

    // MARK: Subscriptions

    /// Keeps an events-only subscription open for the app's lifetime: settings, modes and lists are pushed, no meters.
    func connect() {
        guard events == nil else { return }
        eventsGen += 1
        let gen = eventsGen
        awaitingFullState = true
        let sub = SocketClient.Subscription(events: true, meters: false)
        events = sub
        sub.start { [weak self] frame in
            Task { @MainActor [weak self] in
                guard let self, self.eventsGen == gen else { return }
                switch frame {
                case nil:
                    self.connected = false
                    self.awaitingFullState = true
                case .status(let st)?:
                    self.connected = true
                    self.applyStatus(st)
                case .state(let ev)?:
                    self.connected = true
                    self.applyState(ev)
                }
            }
        }
    }

    func start() {
        connect()
        guard meters == nil else { return }
        metersGen += 1
        let gen = metersGen
        let sub = SocketClient.Subscription(events: false, meters: true)
        meters = sub
        sub.start { [weak self] frame in
            Task { @MainActor [weak self] in
                guard let self, self.metersGen == gen, case .status(let st)? = frame else { return }
                self.applyStatus(st)
                self.updatePeaks(st)
            }
        }
        refreshAll()
        let t = Timer(timeInterval: 3, repeats: true) { [weak self] _ in
            Task { @MainActor [weak self] in self?.refreshAll() }
        }
        RunLoop.main.add(t, forMode: .common)
        listTimer = t
    }

    /// Drops meters and list polling; the events subscription stays so the menu bar icon tracks the daemon.
    func stop() {
        metersGen += 1
        meters?.stop()
        meters = nil
        listTimer?.invalidate()
        listTimer = nil
    }

    func shutdown() {
        stop()
        eventsGen += 1
        events?.stop()
        events = nil
    }

    private func applyStatus(_ st: Status) {
        status = st
        let eq = EqAdopt(
            type: st.eq_type,
            slots: st.eq_slots,
            preamps: st.eq_preamps,
            eqPreset: st.eq_preset,
            fxPreset: st.fx_preset,
            hasPresets: true,
            graphicCompensated: st.graphic_compensated,
            graphicGains: st.graphic_gains,
            proto: st.proto
        )
        if !busy && (st.rev ?? 0) >= rev { adoptEq(eq) } else { daemonProto = st.proto ?? 0 }
        applyHealth(engine: st.engine, callsBypass: st.calls_bypass, calls: st.calls, deviceBypass: st.device_bypass)
        if let v = st.master_volume_db { masterVolumeDb = v }
        if let hw = st.hw_volume { hwVolume = hw }
        if let l = st.loudness { loudness = l }
        activeAppSound = st.active_app_sound
        if st.output_uid != lastOutputUid {
            lastOutputUid = st.output_uid
            refreshOutputs()
        }
        if st.output_uid != suggestionCheckedFor { checkSuggestion(uid: st.output_uid, name: st.output_name) }
    }

    private func adoptPresetLists(
        eq: [String]?,
        legacyPresets: [String]?,
        fx: [String]?,
        eqMenubar: [String]?,
        fxMenubar: [String]?,
        eqUserOrder: [String]?,
        fxUserOrder: [String]?
    ) {
        if let ep = eq { eqPresets = ep; presets = ep } else if let p = legacyPresets { presets = p; eqPresets = p }
        if let fp = fx { fxPresets = fp }
        if let m = eqMenubar { eqMenubarPresets = m }
        if let m = fxMenubar { fxMenubarPresets = m }
        if let u = eqUserOrder { self.eqUserOrder = u }
        if let u = fxUserOrder { self.fxUserOrder = u }
        if eqMenubar != nil || fxMenubar != nil {
            migrateLegacyMenubarPresetsIfNeeded()
        }
    }

    private func adoptPresetResponse(_ r: Response) {
        if r.eq_presets != nil { eqPresetInfo = r.eq_preset_info }
        adoptPresetLists(
            eq: r.eq_presets,
            legacyPresets: r.presets,
            fx: r.fx_presets,
            eqMenubar: r.eq_menubar_presets,
            fxMenubar: r.fx_menubar_presets,
            eqUserOrder: r.eq_user_order,
            fxUserOrder: r.fx_user_order
        )
    }

    private func migrateLegacyMenubarPresetsIfNeeded() {
        guard supportsPresetOrder, !UserDefaults.standard.bool(forKey: "menubarPresetsMigrated") else { return }
        UserDefaults.standard.set(true, forKey: "menubarPresetsMigrated")
        let legacyEq = PinnedPresets.pinned(kind: .eq).filter { eqPresets.contains($0) }
        if eqMenubarPresets.isEmpty && !legacyEq.isEmpty {
            eqMenubarPresets = legacyEq
            sendPresetOrder(kind: .eq, menubar: legacyEq, userOrder: nil)
        }
        let legacyFx = PinnedPresets.pinned(kind: .fx).filter { fxPresets.contains($0) }
        if fxMenubarPresets.isEmpty && !legacyFx.isEmpty {
            fxMenubarPresets = legacyFx
            sendPresetOrder(kind: .fx, menubar: legacyFx, userOrder: nil)
        }
    }

    private func applyState(_ ev: StateEvent) {
        let full = awaitingFullState
        awaitingFullState = false
        daemonProto = ev.proto ?? 0
        if full || ev.eq_presets != nil { eqPresetInfo = ev.eq_preset_info }
        adoptPresetLists(
            eq: ev.eq_presets,
            legacyPresets: ev.presets,
            fx: ev.fx_presets,
            eqMenubar: ev.eq_menubar_presets,
            fxMenubar: ev.fx_menubar_presets,
            eqUserOrder: ev.eq_user_order,
            fxUserOrder: ev.fx_user_order
        )
        if let c = ev.corrections { corrections = c }
        if let l = ev.library { library = l }
        if let d = ev.device_profiles { deviceProfiles = d }
        if let d = ev.device_fx_profiles { deviceFxProfiles = d }
        if let v = ev.app_volumes { receiveAppVolumes(v, rev: ev.rev) }
        activePresetName = ev.active_preset
        holdBypass = holdPressed || ev.hold
        comparing = ev.compare != nil
        compareIsB = ev.compare == "b"
        levelMatch = ev.match_loudness
        compareTrimDb = ev.compare != nil ? ev.compare_trim_db : nil
        applyHealth(engine: ev.engine, callsBypass: ev.calls_bypass, calls: ev.calls, deviceBypass: ev.device_bypass)
        if let d = ev.device_off { deviceOff = Set(d) }
        fallbackPreset = ev.fallback_preset
        fallbackFxPreset = ev.fallback_fx_preset
        if let v = ev.master_volume_db { masterVolumeDb = v }
        if let hw = ev.hw_volume { hwVolume = hw }
        activeAppSound = ev.active_app_sound
        if let sounds = ev.app_sounds { appSounds = sounds }

        let eq = EqAdopt(
            type: ev.eq_type,
            slots: ev.eq_slots,
            preamps: ev.eq_preamps,
            eqPreset: ev.eq_preset,
            fxPreset: ev.fx_preset,
            hasPresets: true,
            eqPresetEdited: ev.eq_preset_edited ?? false,
            fxPresetEdited: ev.fx_preset_edited ?? false,
            graphicCompensated: ev.graphic_compensated,
            graphicGains: ev.graphic_gains,
            proto: ev.proto
        )
        if full {
            epoch += 1
            sendTimer?.cancel()
            dirty = false
            setQueued = false
            ops.removeAll { $0.isSet }
            stash = nil
            pendingEq = nil
            adopt(ev.settings, rev: ev.rev)
            adoptEq(eq)
            if ev.hold && !holdPressed { enqueue(["cmd": "hold", "on": false]) }
        } else if busy {
            daemonProto = ev.proto ?? 0
            if ev.rev > (stash?.rev ?? 0) { stash = (ev.rev, ev.settings, eq) }
        } else if ev.rev >= rev {
            adopt(ev.settings, rev: ev.rev)
            adoptEq(eq)
        }
    }

    private func adoptEq(_ eq: EqAdopt) {
        daemonProto = eq.proto ?? 0
        if let gc = eq.graphicCompensated, gc != graphicCompensated { graphicCompensated = gc }
        if let gg = eq.graphicGains, gg != graphicGains { graphicGains = gg }
        guard supportsEqTypes else { return }
        if let t = eq.type.flatMap(EqType.init(rawValue:)), t != eqType {
            eqType = t
            if t.graphicCount != nil { lastGraphic = t }
        }
        if let slots = eq.slots, slots != eqSlots { eqSlots = slots }
        if let preamps = eq.preamps, preamps != eqPreamps { eqPreamps = preamps }
        if supportsPresetKinds && eq.hasPresets {
            if eq.eqPreset != eqPreset { eqPreset = eq.eqPreset; eqPresetEdited = false }
            if let edited = eq.eqPresetEdited { eqPresetEdited = edited }
            if eq.fxPreset != fxPreset { fxPreset = eq.fxPreset; fxPresetEdited = false }
            if let edited = eq.fxPresetEdited { fxPresetEdited = edited }
        }
    }

    private func applyHealth(engine e: EngineHealth?, callsBypass cb: Bool?, calls c: [CallApp]?, deviceBypass db: Bool?) {
        let e = e ?? EngineHealth()
        if e != engine { engine = e }
        if let cb, cb != callsBypass { callsBypass = cb }
        if (c ?? []) != calls { calls = c ?? [] }
        if (db ?? false) != deviceBypass { deviceBypass = db ?? false }
    }

    private func adopt(_ s: EqSettings, rev r: UInt64) {
        rev = r
        daemonSettings = s
        guard s != settings else { return }
        settings = s
        if let sel = selectedBandIndex, sel >= s.bands.count {
            selectedBandIndex = s.bands.isEmpty ? nil : s.bands.count - 1
        }
    }

    /// Adopts the daemon state carried by a reply. Local edits made while it was in flight are kept
    /// and rebased onto it, so keys this UI did not touch pick up changes made elsewhere.
    private func accept(_ r: Response) {
        guard let s = r.settings, let rv = r.rev, rv >= rev else { return }
        if dirty || setQueued {
            settings = Self.rebase(settings, from: daemonSettings ?? s, onto: s)
            rev = rv
            daemonSettings = s
        } else {
            adopt(s, rev: rv)
        }
    }

    private func settle() {
        guard !busy, let st = stash else { return }
        stash = nil
        if st.rev > rev { adopt(st.settings, rev: st.rev) }
        if st.rev >= rev { adoptEq(st.eq) }
    }

    /// Takes the daemon's settings after a stale or failed write instead of re-applying the edit.
    private func resync() {
        sendTimer?.cancel()
        dirty = false
        setQueued = false
        ops.removeAll { $0.isSet }
        enqueue(["cmd": "get"]) { [weak self] r in
            guard let self, let s = r?.settings, let rv = r?.rev else { return }
            self.adopt(s, rev: rv)
        }
    }

    private func clientMessage(_ r: Response?, _ fallback: String) {
        if let r, !r.ok { message = r.error ?? fallback }
    }

    func clearClip() {
        clipL = false
        clipR = false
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
            if !spectrumPeakHold.isEmpty { spectrumPeakHold.removeAll() }
        } else {
            if spectrumPeaks.count != s.spectrum.count {
                spectrumPeaks = s.spectrum
            } else {
                let d = Float(dt * 18.0)
                for i in 0..<s.spectrum.count { spectrumPeaks[i] = max(s.spectrum[i], spectrumPeaks[i] - d) }
            }
            if spectrumPeakHold.count != s.spectrum.count {
                spectrumPeakHold = s.spectrum
            } else {
                let holdDecay = Float(dt * 10.0)
                for i in 0..<s.spectrum.count { spectrumPeakHold[i] = max(s.spectrum[i], spectrumPeakHold[i] - holdDecay) }
            }
        }
    }

    func setMasterVolume(db: Double) {
        masterVolumeDb = max(-60.0, min(6.0, db))
        DispatchQueue.global(qos: .userInitiated).async {
            _ = SocketClient.call(["cmd": "set_master_volume", "db": db])
        }
    }

    func stepMasterVolume(delta: Double) {
        masterVolumeDb = max(-60.0, min(6.0, masterVolumeDb + delta))
        DispatchQueue.global(qos: .userInitiated).async {
            _ = SocketClient.call(["cmd": "set_master_volume", "delta_db": delta])
        }
    }

    func resetLoudness() {
        DispatchQueue.global(qos: .userInitiated).async {
            _ = SocketClient.call(["cmd": "reset_loudness"])
        }
    }

    func reportFrontApp(bundleId: String) {
        DispatchQueue.global(qos: .utility).async {
            _ = SocketClient.call(["cmd": "front_app", "bundle_id": bundleId])
        }
    }

    func addAppSound(_ sound: AppSound) {
        DispatchQueue.global(qos: .userInitiated).async {
            var r: [String: Any] = ["bundle_id": sound.bundle_id, "trigger": sound.trigger.rawValue]
            if let p = sound.preset { r["preset"] = p }
            if let f = sound.fx_preset { r["fx_preset"] = f }
            _ = SocketClient.call(["cmd": "add_app_sound", "sound": r])
        }
    }

    func removeAppSound(bundleId: String) {
        DispatchQueue.global(qos: .userInitiated).async {
            _ = SocketClient.call(["cmd": "remove_app_sound", "bundle_id": bundleId])
        }
    }

    // MARK: Lists not covered by state frames

    /// Outputs and apps are not pushed; they are fetched in the background on open and every few seconds while visible.
    func refreshAll() {
        connect()
        guard !listsLoading else { return }
        listsLoading = true
        DispatchQueue.global(qos: .utility).async {
            let a = SocketClient.call(["cmd": "list_apps"])
            let o = SocketClient.call(["cmd": "list_outputs"])
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.listsLoading = false
                if let ap = a?.apps { self.apps = self.overlayingVolumes(ap) }
                if let outs = o?.outputs { self.outputs = outs }
            }
        }
    }

    private func refreshOutputs() {
        DispatchQueue.global(qos: .utility).async {
            let o = SocketClient.call(["cmd": "list_outputs"])
            Task { @MainActor [weak self] in if let outs = o?.outputs { self?.outputs = outs } }
        }
    }

    // MARK: Write pipeline

    private func enqueue(_ payload: [String: Any], done: @escaping @MainActor (Response?) -> Void = { _ in }) {
        flushEdits()
        ops.append(Op(make: { payload }, done: done))
        pump()
    }

    private func pump() {
        while !inFlight, !ops.isEmpty {
            let op = ops.removeFirst()
            guard let payload = op.make() else { continue }
            inFlight = true
            let ep = epoch
            opQueue.async {
                let r = SocketClient.call(payload)
                Task { @MainActor [weak self] in
                    guard let self else { return }
                    self.inFlight = false
                    if ep == self.epoch { op.done(r) }
                    self.pump()
                }
            }
        }
        settle()
    }

    private func scheduleSend(after delay: Double) {
        dirty = true
        if delay <= 0 {
            sendTimer?.cancel()
            sendTimer = nil
            flushEdits()
            return
        }
        if sendTimer != nil { return }
        let item = DispatchWorkItem { [weak self] in
            MainActor.assumeIsolated { self?.flushEdits() }
        }
        sendTimer = item
        DispatchQueue.main.asyncAfter(deadline: .now() + delay, execute: item)
    }

    private func flushEdits() {
        sendTimer?.cancel()
        sendTimer = nil
        guard dirty else { return }
        dirty = false
        if !setQueued {
            setQueued = true
            ops.append(Op(make: { [weak self] in self?.makeSet() }, done: { [weak self] r in self?.setDone(r) }, isSet: true))
        }
        pump()
    }

    private func makeSet() -> [String: Any]? {
        setQueued = false
        guard let base = daemonSettings else { return nil }
        var patch = Self.patch(settings, against: base)
        if let eq = pendingEq {
            pendingEq = nil
            patch["eq_type"] = eq.eqType.rawValue
            patch["eq_slots"] = Self.jsonValue(eq.eqSlots)
            if supportsPresetKinds {
                patch["eq_preamps"] = Self.jsonValue(eq.eqPreamps)
                patch["eq_preset"] = eq.eqPreset ?? NSNull()
                patch["fx_preset"] = eq.fxPreset ?? NSNull()
            }
        }
        if patch.isEmpty { return nil }
        return ["cmd": "set", "settings": patch, "base_rev": NSNumber(value: rev)]
    }

    nonisolated private static func jsonValue(_ v: some Encodable) -> Any {
        guard let data = try? JSONEncoder().encode(v), let obj = try? JSONSerialization.jsonObject(with: data) else { return NSNull() }
        return obj
    }

    private func setDone(_ r: Response?) {
        guard let r else {
            message = "eqx is not running"
            return
        }
        if r.code == "stale" {
            message = "Settings were changed elsewhere; showing the latest"
            resync()
        } else if !r.ok {
            message = r.error ?? "Could not apply settings"
            resync()
        } else {
            accept(r)
        }
    }

    /// Sends a pending edit directly; used on quit when the pipeline will not get to run.
    private func flushEditsSync() {
        sendTimer?.cancel()
        guard dirty || setQueued, let base = daemonSettings else { return }
        let patch = Self.patch(settings, against: base)
        if !patch.isEmpty { _ = SocketClient.call(["cmd": "set", "settings": patch], timeoutMs: 500) }
    }

    nonisolated private static func json(_ s: EqSettings) -> [String: Any] {
        guard let data = try? JSONEncoder().encode(s), let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return [:] }
        return obj
    }

    nonisolated private static func same(_ a: Any?, _ b: Any?) -> Bool {
        switch (a, b) {
        case (nil, nil): return true
        case let (x?, y?): return (x as AnyObject).isEqual(y)
        default: return false
        }
    }

    /// Top-level keys that differ from what the daemon has. `correction` is never sent (it has its own
    /// request), and `solo_band` always accompanies `bands` because the daemon clears solo otherwise.
    nonisolated static func patch(_ local: EqSettings, against base: EqSettings) -> [String: Any] {
        let l = json(local), b = json(base)
        var out: [String: Any] = [:]
        for k in Set(l.keys).union(b.keys) where k != "correction" && !same(l[k], b[k]) {
            out[k] = l[k] ?? NSNull()
        }
        if out["bands"] != nil { out["solo_band"] = l["solo_band"] ?? NSNull() }
        return out
    }

    nonisolated static func rebase(_ local: EqSettings, from old: EqSettings, onto new: EqSettings) -> EqSettings {
        let l = json(local), o = json(old), n = json(new)
        var out: [String: Any] = [:]
        for k in Set(l.keys).union(n.keys) {
            let v = k == "correction" || same(l[k], o[k]) ? n[k] : l[k]
            if let v { out[k] = v }
        }
        guard let data = try? JSONSerialization.data(withJSONObject: out), let s = try? JSONDecoder().decode(EqSettings.self, from: data) else { return new }
        return s
    }

    // MARK: Editing

    /// The settings with the type, all slots and preamps, and active preset names.
    func snapshot(label: String = "") -> EqSnapshot {
        var slots = eqSlots
        slots[eqType] = settings.bands
        var preamps = eqPreamps
        preamps[eqType] = PreampSlot(preamp_db: settings.preamp_db, auto_preamp: settings.auto_preamp)
        return EqSnapshot(
            settings: settings,
            eqType: eqType,
            eqSlots: slots,
            eqPreamps: preamps,
            eqPreset: eqPreset,
            fxPreset: fxPreset,
            eqMenubarPresets: eqMenubarPresets,
            fxMenubarPresets: fxMenubarPresets,
            eqUserOrder: eqUserOrder,
            fxUserOrder: fxUserOrder,
            label: label
        )
    }

    func beginUndoGroup(label: String = "") {
        undoStack.append(snapshot(label: label))
        if undoStack.count > 100 { undoStack.removeFirst() }
        redoStack.removeAll()
        typeFeedback = nil
    }

    func mutate(_ block: (inout EqSettings) -> Void, recordUndo: Bool = true) {
        if recordUndo { beginUndoGroup() }
        block(&settings)
        scheduleSend(after: 0.025)
    }

    func undo() {
        guard let prev = undoStack.popLast() else { return }
        redoStack.append(snapshot(label: prev.label))
        typeFeedback = nil
        restore(prev)
    }

    func redo() {
        guard let next = redoStack.popLast() else { return }
        undoStack.append(snapshot(label: next.label))
        typeFeedback = nil
        restore(next)
    }

    /// Restores a snapshot through one `set` carrying the type, every slot/preamp, and preset names.
    private func restore(_ snap: EqSnapshot) {
        let eqOrderChanged = snap.eqMenubarPresets != eqMenubarPresets || snap.eqUserOrder != eqUserOrder
        let fxOrderChanged = snap.fxMenubarPresets != fxMenubarPresets || snap.fxUserOrder != fxUserOrder
        settings = keepingCorrection(snap.settings)
        eqType = snap.eqType
        eqSlots = snap.eqSlots
        eqPreamps = snap.eqPreamps
        eqPreset = snap.eqPreset
        fxPreset = snap.fxPreset
        if supportsPresetOrder {
            if eqOrderChanged {
                setLocalMenubar(snap.eqMenubarPresets, kind: .eq)
                eqUserOrder = snap.eqUserOrder
                sendPresetOrder(kind: .eq, menubar: snap.eqMenubarPresets, userOrder: snap.eqUserOrder)
            }
            if fxOrderChanged {
                setLocalMenubar(snap.fxMenubarPresets, kind: .fx)
                fxUserOrder = snap.fxUserOrder
                sendPresetOrder(kind: .fx, menubar: snap.fxMenubarPresets, userOrder: snap.fxUserOrder)
            }
        }
        if supportsEqTypes { pendingEq = snap }
        scheduleSend(after: 0)
    }

    private func keepingCorrection(_ s: EqSettings) -> EqSettings {
        var out = s
        out.correction = settings.correction
        return out
    }

    func setEnabled(_ on: Bool) {
        mutate { $0.bypass = !on }
    }

    func toggleEnabled() {
        setEnabled(settings.bypass)
    }

    func setEqEnabled(_ on: Bool) {
        mutate { $0.eq_bypass = !on }
    }

    func setEffectsEnabled(_ on: Bool) {
        mutate { $0.effects_bypass = !on }
    }

    // MARK: Hold and compare (daemon modes)

    func setHoldBypass(_ on: Bool) {
        guard holdPressed != on else { return }
        holdPressed = on
        holdBypass = on
        enqueue(["cmd": "hold", "on": on]) { [weak self] r in self?.clientMessage(r, "Could not hold") }
    }

    private var currentSlot: Any { comparing ? (compareIsB ? "b" : "a") : NSNull() }

    private func sendCompare(_ payload: [String: Any]) {
        enqueue(payload) { [weak self] r in
            guard let self else { return }
            self.clientMessage(r, "Could not compare")
            if let r, r.ok { self.accept(r) }
        }
    }

    func setComparing(_ on: Bool) {
        guard on != comparing else { return }
        if on {
            startComparing(slotB: true)
        } else {
            stopComparing()
        }
    }

    func startComparing(slotB: Bool) {
        guard !comparing else {
            selectCompareSlot(b: slotB)
            return
        }
        comparing = true
        compareIsB = slotB
        sendCompare(["cmd": "compare", "slot": slotB ? "b" : "a"])
    }

    func stopComparing(keepB: Bool? = nil) {
        guard comparing else { return }
        if let keepB, keepB != compareIsB {
            sendCompare(["cmd": "compare", "slot": keepB ? "b" : "a"])
        }
        comparing = false
        compareIsB = false
        sendCompare(["cmd": "compare", "slot": NSNull()])
    }

    func selectCompareSlot(b: Bool) {
        guard comparing, b != compareIsB else { return }
        compareIsB = b
        sendCompare(["cmd": "compare", "slot": b ? "b" : "a"])
    }

    /// Starts comparing, or switches between A and B when already comparing.
    func toggleCompareSlot() {
        if comparing { selectCompareSlot(b: !compareIsB) } else { setComparing(true) }
    }

    func copyCurrentToOtherSlot() {
        guard comparing else { return }
        sendCompare(["cmd": "compare_store", "slot": compareIsB ? "a" : "b"])
    }

    func compareWith(eq: String?, fx: String?) {
        guard eq != nil || fx != nil else { return }
        if !comparing {
            comparing = true
            compareIsB = true
        }
        sendCompare(["cmd": "compare_with", "eq": eq ?? NSNull(), "fx": fx ?? NSNull()])
    }

    var compareTrimLabel: String? {
        guard comparing, levelMatch, let t = compareTrimDb, abs(t) >= 0.05 else { return nil }
        return String(format: "%@%.1f dB matched", t < 0 ? "−" : "+", abs(t))
    }

    func setLevelMatch(_ on: Bool) {
        levelMatch = on
        sendCompare(["cmd": "compare", "slot": currentSlot, "match_loudness": on])
    }

    /// Releases hold (if this UI holds it) and ends compare, keeping the slot being heard.
    func endTransientModes(sync: Bool) {
        if sync {
            flushEditsSync()
            if holdPressed { _ = SocketClient.call(["cmd": "hold", "on": false], timeoutMs: 500) }
            if comparing { _ = SocketClient.call(["cmd": "compare", "slot": NSNull()], timeoutMs: 500) }
            holdPressed = false
            return
        }
        setHoldBypass(false)
        setComparing(false)
    }

    // MARK: EQ types

    func setEqType(_ t: EqType) {
        guard supportsEqTypes, t != eqType else { return }
        sendEqChange(["cmd": "set_eq_type", "type": t.rawValue], to: t, undoLabel: "Switch to \(t.label)")
    }

    /// Switches to the 10, 15 or 31-band graphic EQ.
    func setGraphicCount(_ count: Int) {
        if let t = EqType.graphic(count) { setEqType(t) }
    }

    /// Simple, Graphic (the last band count used) or Parametric.
    func setSoundMode(_ m: SoundMode) {
        switch m {
        case .simple: setEqType(.simple)
        case .graphic: setEqType(eqType.graphicCount != nil ? eqType : lastGraphic)
        case .parametric: setEqType(.parametric)
        }
    }

    func copyToParametric() {
        sendEqChange(["cmd": "copy_to_parametric"], to: .parametric, undoLabel: "Copy to Parametric", isCopyToParametric: true)
    }

    /// Resets the active type's bands (and the preamp); the other types keep theirs.
    func resetActiveEq() {
        reset(scope: "eq")
    }

    func resetEffects() {
        reset(scope: "effects")
    }

    func setGraphicCompensation(_ on: Bool) {
        mutate { $0.graphic_compensation = on }
    }

    func addBand(_ band: BandParams) {
        guard settings.bands.count < 64 else { return }
        mutate { s in s.bands.append(band) }
        selectedBandIndex = settings.bands.count - 1
    }

    func removeBand(at idx: Int) {
        mutate { s in
            guard idx < s.bands.count else { return }
            s.bands.remove(at: idx)
            if let solo = s.solo_band {
                s.solo_band = solo == idx ? nil : (solo > idx ? solo - 1 : solo)
            }
        }
        let n = settings.bands.count
        selectedBandIndex = n == 0 ? nil : min(idx, n - 1)
    }

    private func typeSwitchNormalSentence(for t: EqType) -> String {
        let flat = isEqTypeFlat(t) ? " (flat)" : ""
        if isEqPlaying {
            return "Now playing \(t.label)\(flat)."
        }
        return "Switched to \(t.label)\(flat). \(eqOffReason)."
    }

    private func sendEqChange(_ payload: [String: Any], to t: EqType, undoLabel: String, isCopyToParametric: Bool = false) {
        enqueue(payload) { [weak self] r in
            guard let self else { return }
            self.clientMessage(r, "Could not switch to \(t.label)")
            guard let r, r.ok else { return }
            let prevType = self.eqType
            self.beginUndoGroup(label: undoLabel)
            self.eqSlots[self.eqType] = self.settings.bands
            self.eqPreamps[self.eqType] = PreampSlot(preamp_db: self.settings.preamp_db, auto_preamp: self.settings.auto_preamp)
            self.eqType = t
            if t.graphicCount != nil { self.lastGraphic = t }
            self.accept(r)
            self.eqSlots[t] = self.settings.bands
            self.eqPreamps[t] = PreampSlot(preamp_db: self.settings.preamp_db, auto_preamp: self.settings.auto_preamp)
            self.selectedBandIndex = self.settings.bands.isEmpty ? nil : 0
            if isCopyToParametric {
                let tail = self.isEqPlaying
                    ? self.typeSwitchNormalSentence(for: t)
                    : "\(self.eqOffReason)."
                self.typeFeedback = TypeSwitchFeedback(
                    message: "Copied to Parametric. \(tail) \(prevType.label) is unchanged.",
                    canUndo: true
                )
            } else {
                self.typeFeedback = TypeSwitchFeedback(
                    message: self.typeSwitchNormalSentence(for: t),
                    canUndo: true
                )
            }
        }
    }

    // MARK: Presets

    func resetToFlat() {
        resetActiveEq()
    }

    func reset(scope: String) {
        enqueue(["cmd": "reset", "scope": scope]) { [weak self] r in
            guard let self else { return }
            self.clientMessage(r, "Could not reset")
            guard let r, r.ok else { return }
            self.beginUndoGroup(label: scope == "effects" ? "Reset Effects" : "Reset \(self.eqType.label)")
            self.accept(r)
            if scope != "effects" { self.selectedBandIndex = self.settings.bands.isEmpty ? nil : 0 }
        }
    }

    func loadPreset(_ name: String, kind: PresetKind = .eq) {
        enqueue(["cmd": "load_preset", "name": name, "kind": kind.rawValue]) { [weak self] r in
            guard let self else { return }
            self.clientMessage(r, "Could not load \(name)")
            guard let r, r.ok else { return }
            let prevType = self.eqType
            self.beginUndoGroup(label: "Load \(name)")
            self.accept(r)
            if kind == .eq {
                self.eqPreset = name
                self.eqPresetEdited = false
                self.selectedBandIndex = self.settings.bands.isEmpty ? nil : 0
                let type = self.eqType
                let message = type == prevType ? "Loaded \(name)" : "Loaded \(name) in \(type.label)"
                self.typeFeedback = TypeSwitchFeedback(message: message, canUndo: true)
            } else {
                self.fxPreset = name
                self.fxPresetEdited = false
            }
        }
    }

    func savePreset(_ name: String, kind: PresetKind = .eq) {
        enqueue(["cmd": "save_preset", "name": name, "kind": kind.rawValue]) { [weak self] r in
            guard let self else { return }
            self.clientMessage(r, "Could not save preset")
            if let r, r.ok {
                if kind == .eq { self.eqPreset = name; self.eqPresetEdited = false } else { self.fxPreset = name; self.fxPresetEdited = false }
                self.adoptPresetResponse(r)
            }
        }
    }

    func deletePreset(_ name: String, kind: PresetKind = .eq) {
        enqueue(["cmd": "delete_preset", "name": name, "kind": kind.rawValue]) { [weak self] r in
            guard let self else { return }
            self.clientMessage(r, "Could not delete preset")
            if let r, r.ok {
                self.adoptPresetResponse(r)
            }
        }
    }

    func importPreset(name: String, text: String, kind: PresetKind = .eq, overwrite: Bool = false, completion: (@MainActor (Response?) -> Void)? = nil) {
        enqueue(["cmd": "import_preset", "name": name, "text": text, "kind": kind.rawValue, "overwrite": overwrite]) { [weak self] r in
            guard let self else { return }
            if let r, !r.ok {
                if completion == nil || r.code != "exists" {
                    self.message = r.error ?? "Could not import preset"
                }
            } else if r == nil {
                self.message = "eqx is not running"
            } else if let r {
                self.adoptPresetResponse(r)
            }
            completion?(r)
        }
    }

    var userEqPresets: [String] { eqPresets.filter { isUserPreset($0, kind: .eq) } }
    var userFxPresets: [String] { fxPresets.filter { !BuiltinPresets.fxBuiltins.contains($0) } }
    var userPresets: [String] { userEqPresets }

    func nextPresetName(delta: Int, kind: PresetKind) -> String? {
        let all = userPresetsList(for: kind) + builtinPresetsList(for: kind)
        let list = kind == .eq ? all.filter { presetSwitchType($0, kind: .eq) == nil } : all
        guard !list.isEmpty else { return nil }
        let cur = kind == .eq ? eqPreset : fxPreset
        let i = cur.flatMap { list.firstIndex(of: $0) } ?? (delta >= 0 ? -1 : 0)
        let n = list.count
        return list[((i + delta) % n + n) % n]
    }

    func stepPreset(delta: Int, kind: PresetKind) {
        guard let next = nextPresetName(delta: delta, kind: kind) else { return }
        loadPreset(next, kind: kind)
    }

    func uniquePresetName(base: String, kind: PresetKind) -> String {
        let list = Set(presetsList(for: kind))
        var i = 2
        while list.contains("\(base) \(i)") { i += 1 }
        return "\(base) \(i)"
    }

    func eqPresetType(_ name: String) -> EqType? {
        if let info = eqPresetInfo {
            return info[name]?.eq_type.flatMap { EqType(rawValue: $0) }
        }
        let note = BuiltinPresets.typeNote(name, kind: .eq)
        if note == "Graphic" { return .graphic10 }
        return EqType.pickerOrder.first { $0.label == note }
    }

    func presetDescription(_ name: String) -> String? {
        eqPresetInfo?[name]?.description ?? BuiltinPresets.describe(name)
    }

    func presetSwitchType(_ name: String, kind: PresetKind) -> EqType? {
        guard kind == .eq, let type = eqPresetType(name), type != eqType else { return nil }
        if let targetCount = eqType.graphicCount, let presetCount = type.graphicCount, targetCount >= presetCount {
            return nil
        }
        return type
    }

    func presetNote(_ name: String, kind: PresetKind) -> String {
        if kind == .eq {
            if !isUserPreset(name, kind: .eq), eqPresetType(name) == .graphic10 {
                return "Graphic"
            }
            return eqPresetType(name)?.label ?? "EQ"
        }
        return BuiltinPresets.typeNote(name, kind: kind) ?? "Effects"
    }

    func presetLoadNote(_ name: String, kind: PresetKind) -> String? {
        presetSwitchType(name, kind: kind).map { "Load in \($0.label)" }
    }

    func exportParametricText() -> (text: String, count: Int) {
        let codeMap: [FilterType: String] = [
            .Peak: "PK", .LowShelf: "LSC", .HighShelf: "HSC",
            .LowPass: "LPQ", .HighPass: "HPQ", .Notch: "NO",
            .BandPass: "BP", .AllPass: "AP", .TiltShelf: "HSC"
        ]
        let activeBands: [BandParams]
        if eqType.graphicCount != nil && settings.graphic_compensation && graphicCompensated && graphicGains.count == settings.bands.count {
            activeBands = zip(settings.bands, graphicGains).map { b, g in
                var copy = b
                copy.gain_db = g
                return copy
            }
        } else {
            activeBands = settings.bands.filter(\.enabled)
        }
        let tiltOffset = activeBands.filter { $0.enabled && $0.kind == .TiltShelf }.reduce(0.0) { $0 - $1.gain_db / 2.0 }
        var lines = [String(format: "Preamp: %.1f dB", settings.preamp_db + tiltOffset)]
        var currentChannel: ChannelMode = .Stereo
        for (i, b) in activeBands.enumerated() {
            let ch: ChannelMode = (b.channel == .Left || b.channel == .Right) ? b.channel : .Stereo
            if ch != currentChannel {
                lines.append(ch == .Left ? "Channel: L" : (ch == .Right ? "Channel: R" : "Channel: all"))
                currentChannel = ch
            }
            let code = codeMap[b.kind] ?? "PK"
            let hz = Int(b.freq.rounded())
            if b.kind == .TiltShelf {
                lines.append(String(format: "Filter %d: ON HSC 6 dB Fc %d Hz Gain %.1f dB", i + 1, hz, b.gain_db))
            } else if b.kind == .LowPass || b.kind == .HighPass || b.kind == .Notch || b.kind == .BandPass || b.kind == .AllPass {
                lines.append(String(format: "Filter %d: ON %@ Fc %d Hz Q %.2f", i + 1, code, hz, b.q))
            } else {
                lines.append(String(format: "Filter %d: ON %@ Fc %d Hz Gain %.1f dB Q %.2f", i + 1, code, hz, b.gain_db, b.q))
            }
        }
        if currentChannel != .Stereo {
            lines.append("Channel: all")
        }
        return (lines.joined(separator: "\n") + "\n", activeBands.count)
    }

    @discardableResult
    func copyParametricToClipboard() -> Int {
        let out = exportParametricText()
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(out.text, forType: .string)
        return out.count
    }

    struct ApoImportPreview: Equatable {
        var name: String
        var fileName: String
        var text: String
        var preampDb: Double
        var filterCount: Int
        var warnings: [String]
        var kind: PresetKind = .eq
        var effectCount: Int = 0
    }

    func parseParametricPreview(url: URL) -> ApoImportPreview? {
        guard let text = try? String(contentsOf: url, encoding: .utf8) else { return nil }
        let fileName = url.lastPathComponent
        var base = url.deletingPathExtension().lastPathComponent
        if base.lowercased().hasSuffix(" parametriceq") {
            base = String(base.dropLast(" parametriceq".count))
        }
        return parseParametricPreview(text: text, fileName: fileName, suggestedName: base)
    }

    func parseParametricPreview(text: String, fileName: String, suggestedName: String) -> ApoImportPreview? {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        let cleanName = suggestedName.trimmingCharacters(in: .whitespacesAndNewlines)
        let fallbackName = cleanName.isEmpty ? "Imported preset" : cleanName

        // Check FX preset JSON
        if trimmed.hasPrefix("{"), let data = trimmed.data(using: .utf8),
           let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
           let effects = obj["effects"] as? [[String: Any]] {
            return ApoImportPreview(
                name: fallbackName,
                fileName: fileName,
                text: text,
                preampDb: 0,
                filterCount: 0,
                warnings: effects.isEmpty ? ["FX preset has 0 effects."] : [],
                kind: .fx,
                effectCount: effects.count
            )
        }

        // Check Peace .peace INI format
        if trimmed.contains("[General]") || trimmed.contains("Frequency1=") {
            var preamp = 0.0
            var count = 0
            for rawLine in text.components(separatedBy: .newlines) {
                let line = rawLine.trimmingCharacters(in: .whitespaces)
                if line.lowercased().hasPrefix("preamp="),
                   let v = Double(line.dropFirst("preamp=".count).replacingOccurrences(of: ",", with: ".")) {
                    preamp = v
                } else if line.lowercased().hasPrefix("frequency"), line.contains("=") {
                    count += 1
                }
            }
            let warnings = count == 0 ? ["No EQ bands found in Peace preset."] : []
            return ApoImportPreview(name: fallbackName, fileName: fileName, text: text, preampDb: preamp, filterCount: count, warnings: warnings, kind: .eq)
        }

        // Check macOS .aupreset XML plist
        if trimmed.hasPrefix("<?xml") || trimmed.hasPrefix("<plist") {
            var warnings: [String] = []
            if trimmed.contains("<key>data</key>") && trimmed.contains("<data>") {
                warnings.append("Opaque binary AudioUnit data blobs cannot be imported; only readable band dictionaries are supported.")
            }
            return ApoImportPreview(name: fallbackName, fileName: fileName, text: text, preampDb: 0, filterCount: 0, warnings: warnings, kind: .eq)
        }

        let supported: Set<String> = ["PK", "PEQ", "MODAL", "LSC", "HSC", "LS", "HS", "LP", "LPQ", "HP", "HPQ", "NO", "NOTCH", "BP", "AP"]
        var preamp = 0.0
        var count = 0
        var graphicPoints = 0
        var convolutionCount = 0
        var skipped: [String] = []
        for rawLine in text.components(separatedBy: .newlines) {
            let line = rawLine.trimmingCharacters(in: .whitespaces)
            if line.isEmpty || line.hasPrefix("#") { continue }
            let low = line.lowercased()
            if low.hasPrefix("preamp:") {
                let parts = line.dropFirst("preamp:".count).trimmingCharacters(in: .whitespaces).split(separator: " ")
                if let first = parts.first, let v = Double(first.replacingOccurrences(of: ",", with: ".")) { preamp += v }
                continue
            }
            if low.hasPrefix("graphiceq:") {
                let pts = line.dropFirst("graphiceq:".count).split(separator: ";").filter { !$0.trimmingCharacters(in: .whitespaces).isEmpty }
                graphicPoints += pts.count
                count += min(31, max(1, pts.count / 4))
                continue
            }
            if low.hasPrefix("convolution:") {
                convolutionCount += 1
                continue
            }
            if low.hasPrefix("filter"), let colon = line.firstIndex(of: ":") {
                let tokens = line[line.index(after: colon)...].trimmingCharacters(in: .whitespaces)
                    .components(separatedBy: .whitespaces).filter { !$0.isEmpty }
                guard tokens.count >= 2, tokens[0].uppercased() == "ON" else { continue }
                let code = tokens[1].uppercased()
                if supported.contains(code) { count += 1 }
                else if code != "NONE" && !skipped.contains(code) { skipped.append(code) }
            }
        }
        var warnings: [String] = []
        if graphicPoints > 0 {
            warnings.append("GraphicEQ (\(graphicPoints) points) will be fitted with peak filters.")
        }
        if convolutionCount > 0 {
            warnings.append("Convolution IR is an effect and is not stored in EQ-only presets.")
        }
        if !skipped.isEmpty {
            warnings.append("Unsupported filter type ignored: \(skipped.joined(separator: ", "))")
        }
        if count == 0 && convolutionCount == 0 {
            warnings.append("No supported filters found, so the preset would be flat.")
        }
        return ApoImportPreview(name: fallbackName, fileName: fileName, text: text, preampDb: preamp, filterCount: count, warnings: warnings, kind: .eq)
    }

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

    func setDeviceProfile(uid: String, preset: String?, kind: PresetKind = .eq) {
        enqueue(["cmd": "set_device_profile", "uid": uid, "preset": preset ?? NSNull(), "kind": kind.rawValue]) { [weak self] r in
            guard let self else { return }
            if let dp = r?.device_profiles { self.deviceProfiles = dp }
            if let fp = r?.device_fx_profiles { self.deviceFxProfiles = fp }
            if let r, !r.ok { self.message = r.error ?? "Could not save" }
        }
    }

    func setDeviceOff(uid: String, off: Bool) {
        enqueue(["cmd": "set_device_off", "uid": uid, "off": off]) { [weak self] r in
            guard let self else { return }
            if let d = r?.device_off { self.deviceOff = Set(d) }
            if let r, !r.ok { self.message = r.error ?? "Could not change output state" }
        }
    }

    func setFallbackPreset(_ preset: String?, kind: PresetKind = .eq) {
        enqueue(["cmd": "set_fallback_preset", "preset": preset ?? NSNull(), "kind": kind.rawValue]) { [weak self] r in
            guard let self else { return }
            if let r, !r.ok {
                self.message = r.error ?? "Could not set fallback preset"
                return
            }
            if let r {
                self.fallbackPreset = r.fallback_preset
                self.fallbackFxPreset = r.fallback_fx_preset
            }
        }
    }

    func setCallsBypass(_ on: Bool) {
        enqueue(["cmd": "calls", "bypass": on]) { [weak self] r in
            guard let self else { return }
            if let cb = r?.calls_bypass { self.callsBypass = cb }
            if let c = r?.calls { self.calls = c }
            if let r, !r.ok { self.message = r.error ?? "Could not update call bypass" }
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
        if let s = r.settings {
            settings.correction = s.correction
            daemonSettings?.correction = s.correction
        }
        if let cs = r.corrections { corrections = cs }
        if let lib = r.library { library = lib }
    }

    func searchAutoEq(_ query: String, refresh: Bool = false) {
        searchOnline(source: "autoeq", query: query, refresh: refresh)
    }

    func searchOnline(source: String, query: String, refresh: Bool = false) {
        onlineSource = source
        let q = query.trimmingCharacters(in: .whitespaces)
        guard !q.isEmpty else { autoEqHits = []; return }
        autoEqSearching = true
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "online_search", "source": source, "query": q, "refresh": refresh], timeoutMs: 15000)
            Task { @MainActor [weak self] in
                self?.autoEqSearching = false
                if let r, !r.ok { self?.message = r.error ?? "Search failed" }
                self?.autoEqHits = r?.autoeq_hits ?? []
            }
        }
    }

    func applyAutoEq(_ hit: AutoEqHit) {
        applyOnline(source: hit.source.caseInsensitiveCompare("Spinorama") == .orderedSame ? "spinorama" : "autoeq", hit: hit)
    }

    func applyOnline(source: String, hit: AutoEqHit) {
        autoEqApplying = hit.path
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "online_apply", "source": source, "path": hit.path, "name": hit.name, "kind": "correction"], timeoutMs: 15000)
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.autoEqApplying = nil
                self.handleCorrectionResponse(r, failure: "Could not download that profile")
                if r?.ok == true { self.suggestion = nil }
            }
        }
    }

    func downloadAutoEqIr(_ hit: AutoEqHit, linearPhase: Bool = false, apply: Bool = true, completion: (@MainActor (Response?) -> Void)? = nil) {
        autoEqDownloadingIr = hit.path
        let sr = Int(sampleRate.rounded())
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call([
                "cmd": "auto_eq_download_ir",
                "path": hit.path,
                "name": hit.name,
                "linear_phase": linearPhase,
                "sample_rate": sr == 44100 ? 44100 : 48000,
                "apply": apply,
            ], timeoutMs: 20000)
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.autoEqDownloadingIr = nil
                if let r, !r.ok {
                    self.message = r.error ?? "Could not download IR"
                } else if let r {
                    if let list = r.irs { self.irFiles = list }
                    if let st = r.settings { self.settings = st }
                }
                completion?(r)
            }
        }
    }

    func exportPreset(name: String? = nil, kind: PresetKind = .eq, format: String = "parametric", completion: @escaping @MainActor (String?) -> Void) {
        var req: [String: Any] = ["cmd": "export_preset", "kind": kind.rawValue, "format": format]
        if let name, !name.isEmpty { req["name"] = name }
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(req, timeoutMs: 8000)
            Task { @MainActor [weak self] in
                if let text = r?.exported_text {
                    completion(text)
                } else if kind == .eq && (name == nil || name?.isEmpty == true) {
                    completion(self?.exportParametricText().text)
                } else {
                    self?.message = r?.error ?? "Export failed"
                    completion(nil)
                }
            }
        }
    }

    func exportCorrection(output: String? = nil, completion: @escaping @MainActor (String?) -> Void) {
        var req: [String: Any] = ["cmd": "export_correction"]
        if let output, !output.isEmpty { req["output"] = output }
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(req, timeoutMs: 8000)
            Task { @MainActor [weak self] in
                if let text = r?.exported_text {
                    completion(text)
                } else {
                    self?.message = r?.error ?? "Export failed"
                    completion(nil)
                }
            }
        }
    }

    func exportIrWav(to url: URL, includeCorrection: Bool, frames: Int = 4096, completion: @escaping @MainActor (Bool, String?) -> Void) {
        let sr = Int(sampleRate.rounded())
        let req: [String: Any] = [
            "cmd": "export_ir_wav",
            "path": url.path,
            "include_correction": includeCorrection,
            "sample_rate": sr > 0 ? sr : 48000,
            "frames": frames,
        ]
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(req, timeoutMs: 10000)
            Task { @MainActor [weak self] in
                let ok = r?.ok ?? false
                if !ok { self?.message = r?.error ?? "Could not export FIR WAV" }
                completion(ok, r?.error)
            }
        }
    }

    func importIr(from url: URL, overwrite: Bool = true, completion: (@MainActor (String?) -> Void)? = nil) {
        let path = url.path
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "import_ir", "path": path, "overwrite": overwrite], timeoutMs: 10000)
            Task { @MainActor [weak self] in
                guard let self else { return }
                if let r, r.ok, let irName = r.ir_name {
                    if let list = r.irs { self.irFiles = list }
                    completion?(irName)
                } else {
                    self.message = r?.error ?? "Could not import impulse response"
                    completion?(nil)
                }
            }
        }
    }

    func exportBackup(includeIrs: Bool = true, completion: @escaping @MainActor (String?) -> Void) {
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "export_backup", "include_irs": includeIrs], timeoutMs: 15000)
            Task { @MainActor [weak self] in
                if let text = r?.exported_text {
                    completion(text)
                } else {
                    self?.message = r?.error ?? "Could not export backup"
                    completion(nil)
                }
            }
        }
    }

    func importBackup(from url: URL, overwrite: Bool = false, completion: @escaping @MainActor (Bool, String) -> Void) {
        DispatchQueue.global(qos: .userInitiated).async {
            guard let data = try? String(contentsOf: url, encoding: .utf8) else {
                Task { @MainActor in completion(false, "Could not read \(url.lastPathComponent)") }
                return
            }
            let r = SocketClient.call(["cmd": "import_backup", "data": data, "overwrite": overwrite], timeoutMs: 15000)
            Task { @MainActor [weak self] in
                guard let self else { return }
                if let r, r.ok {
                    self.adoptPresetResponse(r)
                    if let cs = r.corrections { self.corrections = cs }
                    if let lib = r.library { self.library = lib }
                    if let list = r.irs { self.irFiles = list }
                    completion(true, r.backup_summary ?? "Backup imported")
                } else {
                    let err = r?.error ?? "Could not import backup"
                    self.message = err
                    completion(false, err)
                }
            }
        }
    }

    func presentSavePanel(defaultName: String, allowedExtensions: [String], title: String, text: String, completion: (@MainActor (URL) -> Void)? = nil) {
        let p = NSSavePanel()
        p.title = title
        p.nameFieldStringValue = defaultName
        p.allowedContentTypes = allowedExtensions.compactMap { UTType(filenameExtension: $0) }
        p.begin { resp in
            guard resp == .OK, let url = p.url else { return }
            do {
                try text.write(to: url, atomically: true, encoding: .utf8)
                completion?(url)
            } catch {
                self.message = "Could not save \(url.lastPathComponent): \(error.localizedDescription)"
            }
        }
    }

    static var importPresetAllowedTypes: [UTType] {
        [.plainText, .json] + ["peace", "aupreset", "apo"].compactMap { UTType(filenameExtension: $0) }
    }

    func clipboardImportPreview() -> ApoImportPreview? {
        guard let text = NSPasteboard.general.string(forType: .string) else { return nil }
        return parseParametricPreview(text: text, fileName: "Clipboard", suggestedName: "Clipboard preset")
    }

    func presentExportEqPanel(format: String = "parametric", onDone: @escaping @MainActor (String) -> Void) {
        let base = (eqPreset?.isEmpty == false ? eqPreset! : "eqx-eq")
        let ext = format == "apo" ? "txt" : "txt"
        exportPreset(kind: .eq, format: format) { [weak self] text in
            guard let self, let text else { return }
            self.presentSavePanel(defaultName: "\(base).\(ext)", allowedExtensions: ["txt", "apo"], title: "Export EQ Preset", text: text) { url in
                onDone("Exported \(url.lastPathComponent)")
            }
        }
    }

    func presentExportFxPanel(onDone: @escaping @MainActor (String) -> Void) {
        let base = (fxPreset?.isEmpty == false ? fxPreset! : "eqx-effects")
        exportPreset(kind: .fx, format: "json") { [weak self] text in
            guard let self, let text else { return }
            self.presentSavePanel(defaultName: "\(base).json", allowedExtensions: ["json"], title: "Export Effects Preset", text: text) { url in
                onDone("Exported \(url.lastPathComponent)")
            }
        }
    }

    func presentExportFirWavPanel(includeCorrection: Bool = true, onDone: @escaping @MainActor (String) -> Void) {
        let base = (eqPreset?.isEmpty == false ? eqPreset! : "eqx-fir")
        let p = NSSavePanel()
        p.title = "Export FIR Impulse Response (.wav)"
        p.nameFieldStringValue = "\(base).wav"
        p.allowedContentTypes = [.wav]
        p.begin { [weak self] resp in
            guard resp == .OK, let url = p.url else { return }
            self?.exportIrWav(to: url, includeCorrection: includeCorrection) { ok, err in
                onDone(ok ? "Exported \(url.lastPathComponent)" : (err ?? "Could not export FIR WAV"))
            }
        }
    }

    func presentExportCorrectionPanel(onDone: @escaping @MainActor (String) -> Void) {
        let base = settings.correction?.name ?? "correction"
        exportCorrection { [weak self] text in
            guard let self, let text else { return }
            self.presentSavePanel(defaultName: "\(base).txt", allowedExtensions: ["txt"], title: "Export Headphone Correction", text: text) { url in
                onDone("Exported \(url.lastPathComponent)")
            }
        }
    }

    func presentExportBackupPanel(onDone: @escaping @MainActor (String) -> Void) {
        exportBackup(includeIrs: true) { [weak self] json in
            guard let self, let json else { return }
            self.presentSavePanel(defaultName: "eqx-backup.json", allowedExtensions: ["json"], title: "Export eqx Backup", text: json) { url in
                onDone("Exported \(url.lastPathComponent)")
            }
        }
    }

    func presentImportBackupPanel(onDone: @escaping @MainActor (String) -> Void) {
        let p = NSOpenPanel()
        p.title = "Import eqx Backup"
        p.allowedContentTypes = [.json]
        p.allowsMultipleSelection = false
        p.begin { [weak self] resp in
            guard resp == .OK, let url = p.url else { return }
            self?.importBackup(from: url, overwrite: false) { _, msg in
                onDone(msg)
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

    func setCorrection(_ c: Correction?) {
        var payload: [String: Any] = ["cmd": "set_correction"]
        if let c, let data = try? JSONEncoder().encode(c), let obj = try? JSONSerialization.jsonObject(with: data) {
            payload["correction"] = obj
        } else {
            payload["correction"] = NSNull()
        }
        enqueue(payload) { [weak self] r in self?.handleCorrectionResponse(r, failure: "Could not change correction") }
    }

    func useSavedCorrection(_ name: String) {
        guard var c = library[name] else { return }
        c.enabled = true
        settings.correction = c
        setCorrection(c)
    }

    func forgetCorrection(_ name: String) {
        enqueue(["cmd": "forget_correction", "name": name]) { [weak self] r in self?.handleCorrectionResponse(r, failure: "Could not remove saved correction") }
    }

    func setCorrectionEnabled(_ on: Bool) {
        guard var c = settings.correction else { return }
        c.enabled = on
        settings.correction = c
        setCorrection(c)
    }

    func adjustCorrection(strength: Double? = nil, bassDb: Double? = nil, tiltDb: Double? = nil, keepBass: Bool? = nil) {
        var payload: [String: Any] = ["cmd": "correction_adjust"]
        if let strength { payload["strength"] = strength }
        if let bassDb { payload["bass_db"] = bassDb }
        if let tiltDb { payload["tilt_db"] = tiltDb }
        if let keepBass { payload["keep_bass"] = keepBass }
        enqueue(payload) { [weak self] r in self?.handleCorrectionResponse(r, failure: "Could not adjust correction") }
    }

    func resetCorrectionAdjustments() {
        adjustCorrection(strength: 100.0, bassDb: 0.0, tiltDb: 0.0, keepBass: false)
    }

    func importCorrection(from url: URL) {
        guard let text = try? String(contentsOf: url, encoding: .utf8) else {
            message = "Could not read \(url.lastPathComponent)"
            return
        }
        var name = url.deletingPathExtension().lastPathComponent
        if name.hasSuffix(" ParametricEQ") { name = String(name.dropLast(" ParametricEQ".count)) }
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "import_correction", "name": name, "text": text])
            Task { @MainActor [weak self] in self?.handleCorrectionResponse(r, failure: "That file has no filters eqx can read") }
        }
    }


    // MARK: Apps

    private func overlayingVolumes(_ list: [AppInfo]) -> [AppInfo] {
        guard let v = appVolumes else { return list }
        return list.map { a in
            var a = a
            a.controlled = v[a.key] != nil
            a.gain = v[a.key] ?? 1.0
            return a
        }
    }

    /// Pushed app volumes are held back while this UI's own writes are in flight, then applied if not older than them.
    private func receiveAppVolumes(_ v: [String: Double], rev: UInt64) {
        if appWrites > 0 {
            if rev >= (appStash?.rev ?? 0) { appStash = (rev, v) }
            return
        }
        applyAppVolumes(v)
    }

    private func applyAppVolumes(_ v: [String: Double]) {
        appVolumes = v
        apps = overlayingVolumes(apps)
        if isLive, v.keys.contains(where: { k in !apps.contains { $0.key == k } }) { refreshAll() }
    }

    private func sendApp(_ payload: [String: Any]) {
        appWrites += 1
        appQueue.async {
            let r = SocketClient.call(payload)
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.appWrites -= 1
                if let rv = r?.rev { self.appAckRev = max(self.appAckRev, rv) }
                if let r, !r.ok { self.message = r.error ?? "Could not change app volume" }
                if self.appWrites == 0, let st = self.appStash {
                    self.appStash = nil
                    if st.rev >= self.appAckRev { self.applyAppVolumes(st.volumes) }
                }
            }
        }
    }

    func setAppVolume(key: String, gain: Double) {
        if let idx = apps.firstIndex(where: { $0.key == key }) {
            apps[idx].gain = gain
            apps[idx].controlled = true
        }
        appVolumes?[key] = gain
        sendApp(["cmd": "set_app_volume", "key": key, "gain": gain])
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
        appVolumes?[key] = nil
        sendApp(["cmd": "clear_app", "key": key])
    }

    private static func enclosingAppURL(for url: URL) -> URL {
        let components = url.standardizedFileURL.pathComponents
        if let firstAppIdx = components.firstIndex(where: { $0.hasSuffix(".app") }) {
            return NSURL.fileURL(withPathComponents: Array(components[...firstAppIdx])) ?? url
        }
        return url
    }

    func icon(for app: AppInfo) -> NSImage {
        if let cached = iconCache[app.key] { return cached }
        var img: NSImage?
        if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: app.key) {
            img = NSWorkspace.shared.icon(forFile: Self.enclosingAppURL(for: url).path)
        } else if app.pid > 0, let running = NSRunningApplication(processIdentifier: app.pid) {
            if let url = running.bundleURL {
                img = NSWorkspace.shared.icon(forFile: Self.enclosingAppURL(for: url).path)
            } else {
                img = running.icon
            }
        }
        let resolved = img ?? NSImage(systemSymbolName: "app", accessibilityDescription: nil) ?? NSImage()
        iconCache[app.key] = resolved
        return resolved
    }

    // MARK: Effects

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
            } else if on, s.effects.count < 16 {
                s.effects.append(kind.makeDefault())
            }
        }
    }

    func addEffect(_ kind: EffectKind) {
        mutate { s in
            if s.effects.count < 16 {
                s.effects.append(kind.makeDefault())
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

    var irFiles: [String] = []

    func refreshIrs() {
        DispatchQueue.global(qos: .utility).async {
            let r = SocketClient.call(["cmd": "list_irs"])
            Task { @MainActor [weak self] in
                if let list = r?.irs { self?.irFiles = list }
            }
        }
    }

    func setConvolverIr(at idx: Int, path: String) {
        mutate { s in
            guard idx < s.effects.count, case .Convolver(var c) = s.effects[idx] else { return }
            c.ir_path = path
            s.effects[idx] = .Convolver(c)
        }
    }

    var audioUnits: [AuItem] = []

    func refreshAudioUnits() {
        DispatchQueue.global(qos: .utility).async {
            let r = SocketClient.call(["cmd": "list_audio_units"], timeoutMs: 8000)
            Task { @MainActor [weak self] in
                if let list = r?.audio_units { self?.audioUnits = list }
            }
        }
    }

    func addAudioUnit(_ item: AuItem) {
        DispatchQueue.global(qos: .userInitiated).async {
            let r = SocketClient.call(["cmd": "add_audio_unit", "subtype": item.subtype, "manufacturer": item.manufacturer], timeoutMs: 5000)
            Task { @MainActor [weak self] in
                guard let self else { return }
                if let r, !r.ok { self.message = r.error ?? "Failed to add Audio Unit" }
                if let st = r?.settings { self.settings = st }
            }
        }
    }

    var startAtLogin = false

    nonisolated private static var launchAgentPlistUrl: URL {
        URL(fileURLWithPath: NSHomeDirectory())
            .appendingPathComponent("Library/LaunchAgents/dev.lazykern.eqx.plist")
    }

    nonisolated private static func findEqxBinaryForLaunchAgent() -> String? {
        if let dir = Bundle.main.executableURL?.deletingLastPathComponent() {
            let p = dir.appendingPathComponent("eqx").path
            if FileManager.default.isExecutableFile(atPath: p) { return p }
        }
        let candidates = [
            "\(NSHomeDirectory())/Applications/eqx.app/Contents/MacOS/eqx",
            "/Applications/eqx.app/Contents/MacOS/eqx",
        ]
        return candidates.first { FileManager.default.isExecutableFile(atPath: $0) }
    }

    nonisolated private static func setLaunchAgentFallback(_ on: Bool) -> Result<Bool, Error> {
        let plist = launchAgentPlistUrl
        if on {
            guard let exe = findEqxBinaryForLaunchAgent() else {
                return .failure(NSError(domain: "eqx", code: 1, userInfo: [NSLocalizedDescriptionKey: "eqx.app not found; run `just install` first"]))
            }
            let home = NSHomeDirectory()
            let body = """
            <?xml version="1.0" encoding="UTF-8"?>
            <!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
            <plist version="1.0"><dict>
            <key>Label</key><string>dev.lazykern.eqx</string>
            <key>ProgramArguments</key><array><string>\(exe)</string><string>run</string></array>
            <key>RunAtLoad</key><true/>
            <key>KeepAlive</key><false/>
            <key>StandardOutPath</key><string>\(home)/.config/eqx/daemon.log</string>
            <key>StandardErrorPath</key><string>\(home)/.config/eqx/daemon.log</string>
            </dict></plist>
            """
            do {
                try FileManager.default.createDirectory(at: plist.deletingLastPathComponent(), withIntermediateDirectories: true)
                try FileManager.default.createDirectory(atPath: "\(home)/.config/eqx", withIntermediateDirectories: true)
                try body.write(to: plist, atomically: true, encoding: .utf8)
                return .success(true)
            } catch {
                return .failure(error)
            }
        } else {
            do {
                if FileManager.default.fileExists(atPath: plist.path) {
                    try FileManager.default.removeItem(at: plist)
                }
                return .success(false)
            } catch {
                return .failure(error)
            }
        }
    }

    func refreshLogin() {
        DispatchQueue.global(qos: .utility).async {
            let r = SocketClient.call(["cmd": "login_item"])
            let enabled = r?.login ?? FileManager.default.fileExists(atPath: Self.launchAgentPlistUrl.path)
            Task { @MainActor [weak self] in self?.startAtLogin = enabled }
        }
    }

    func setStartAtLogin(_ on: Bool) {
        let prev = startAtLogin
        startAtLogin = on
        DispatchQueue.global(qos: .userInitiated).async {
            if let r = SocketClient.call(["cmd": "login_item", "on": on], timeoutMs: 5000) {
                Task { @MainActor [weak self] in
                    if !r.ok {
                        self?.message = r.error ?? "Could not change Start at login"
                        self?.startAtLogin = r.login ?? prev
                    } else if let v = r.login {
                        self?.startAtLogin = v
                    }
                }
            } else {
                let res = Self.setLaunchAgentFallback(on)
                Task { @MainActor [weak self] in
                    switch res {
                    case .success(let v):
                        self?.startAtLogin = v
                    case .failure(let err):
                        self?.message = "Could not change Start at login: \(err.localizedDescription)"
                        self?.startAtLogin = prev
                    }
                }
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

    func stopEngine() {
        DaemonLauncher.keepAliveOnDaemonStop = true
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            _ = SocketClient.call(["cmd": "quit"], timeoutMs: 1000)
            DispatchQueue.main.async {
                self?.connected = false
            }
        }
    }

    func quitAll() {
        DispatchQueue.global(qos: .userInitiated).async {
            _ = SocketClient.call(["cmd": "quit"], timeoutMs: 1000)
            DispatchQueue.main.async { NSApp.terminate(nil) }
        }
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
    static let eqBuiltins = [
        "Flat", "Bass boost", "Bass reduction", "Treble boost", "Treble reduction", "Vocal", "Warm", "V-shape",
        "Pop", "Rock", "Electronic", "Hip-Hop", "Jazz", "Classical", "Acoustic", "Cinema - movie",
        "Podcast - speech", "Late night", "Harman tilt", "De-mud",
        "Rumble cut", "Less boxy", "Softer highs",
    ]
    static let fxBuiltins = [
        "None", "Small speakers", "Podcast and voice", "Late night",
        "Warm analog", "Room space", "Cinema", "Punch and sparkle",
    ]
    static func describe(_ name: String) -> String? {
        switch name {
        case "Flat": return "No change"
        case "None": return "No effects"
        case "Bass boost": return "More low end"
        case "Bass reduction": return "Less boom without boosting the highs"
        case "Treble boost": return "More detail and air"
        case "Treble reduction": return "Softer top end without boosting the lows"
        case "Vocal": return "Voices forward"
        case "Warm": return "Softer, darker top"
        case "V-shape": return "Bass and treble up"
        case "Pop": return "Forward bass and crisp chorus shine"
        case "Rock": return "Punchy drums and guitar bite"
        case "Electronic": return "Punchy lows, crisp highs"
        case "Hip-Hop": return "Deep sub-bass and vocal snap"
        case "Jazz": return "Warm upright bass and clear brass"
        case "Classical": return "Natural air and orchestral depth"
        case "Acoustic": return "Natural mids"
        case "Podcast - speech": return "Clear dialogue"
        case "Late night": return "Less bass with dialogue brought forward"
        case "Cinema - movie": return "Fuller bass and clearer dialogue"
        case "Harman tilt": return "Balanced sub-bass warmth and gentle top-end polish"
        case "De-mud": return "Clears boxy low-mids with a touch of air"
        case "Rumble cut": return "Rolls off the deepest bass below 30 Hz"
        case "Less boxy": return "Gently cuts the low mids around 250 Hz"
        case "Softer highs": return "Softens upper-mid and treble bite"
        default: return nil
        }
    }

    static func typeNote(_ name: String, kind: PresetKind) -> String? {
        if kind == .fx {
            switch name {
            case "None": return "No effects"
            case "Small speakers", "Late night", "Warm analog", "Room space", "Punch and sparkle": return "2 effects"
            case "Podcast and voice", "Cinema": return "3 effects"
            default: return nil
            }
        }
        switch name {
        case "Flat", "Bass boost", "Bass reduction", "Treble boost", "Treble reduction", "Vocal", "Warm", "V-shape", "Pop", "Rock", "Electronic", "Hip-Hop", "Jazz", "Classical", "Acoustic", "Cinema - movie": return "Graphic"
        case "Podcast - speech", "Late night", "Harman tilt", "De-mud", "Rumble cut", "Less boxy", "Softer highs": return "Parametric"
        default: return nil
        }
    }
}

struct ImportExportReceivers: ViewModifier {
    var store: EqxStore
    var onImportFile: () -> Void
    var onImportPreview: (EqxStore.ApoImportPreview) -> Void
    var onFeedback: (String) -> Void

    func body(content: Content) -> some View {
        content
            .onReceive(NotificationCenter.default.publisher(for: .eqxImportPreset)) { _ in
                onImportFile()
            }
            .onReceive(NotificationCenter.default.publisher(for: .eqxImportClipboard)) { _ in
                if let preview = store.clipboardImportPreview() {
                    onImportPreview(preview)
                } else {
                    onFeedback("Clipboard has no readable EQ or FX preset")
                }
            }
            .onReceive(NotificationCenter.default.publisher(for: .eqxExportEq)) { _ in
                store.presentExportEqPanel(onDone: onFeedback)
            }
            .onReceive(NotificationCenter.default.publisher(for: .eqxExportFir)) { _ in
                store.presentExportFirWavPanel(includeCorrection: true, onDone: onFeedback)
            }
            .onReceive(NotificationCenter.default.publisher(for: .eqxExportFx)) { _ in
                store.presentExportFxPanel(onDone: onFeedback)
            }
            .onReceive(NotificationCenter.default.publisher(for: .eqxExportCorrection)) { _ in
                store.presentExportCorrectionPanel(onDone: onFeedback)
            }
            .onReceive(NotificationCenter.default.publisher(for: .eqxExportBackup)) { _ in
                store.presentExportBackupPanel(onDone: onFeedback)
            }
            .onReceive(NotificationCenter.default.publisher(for: .eqxImportBackup)) { _ in
                store.presentImportBackupPanel(onDone: onFeedback)
            }
    }
}
