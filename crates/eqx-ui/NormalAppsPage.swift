import AppKit
import SwiftUI

struct NormalAppsPage: View {
    @Bindable var store: EqxStore
    @Bindable var ui: NormalUiState
    var narrow: Bool
    var wide: Bool

    @State private var soundBundleId: String = ""
    @State private var soundEqPreset: String? = nil
    @State private var soundFxPreset: String? = nil
    @State private var soundTrigger: AppSoundTrigger = .playing

    var body: some View {
        let inset: CGFloat = narrow ? 18 : 24
        let playingCount = store.apps.filter(\.running).count
        let callKeys = Set(store.calls.map(\.key))
        let callNote = store.callsBypass ? StatusNotice.callsNote(store.calls) : nil

        VStack(spacing: 0) {
            // Sub-bar (40px)
            HStack(spacing: 14) {
                Text("Apps").font(NormalFont.body).foregroundStyle(NormalColor.text)
                Text("\(playingCount) app\(playingCount == 1 ? "" : "s") are playing. Each volume applies before the EQ.")
                    .font(NormalFont.body).foregroundStyle(NormalColor.mid).lineLimit(1)
                Spacer(minLength: 8)
                HStack(spacing: 8) {
                    boostTag
                    if !narrow {
                        Text("Above 100% is a boost. The limiter keeps it from clipping.")
                            .font(NormalFont.body).foregroundStyle(NormalColor.mid).lineLimit(1)
                    }
                }
            }
            .padding(.horizontal, inset)
            .frame(height: 40)
            Rectangle().fill(NormalColor.line).frame(height: 1)

            ScrollView {
                VStack(spacing: 2) {
                    if let callNote {
                        HStack(spacing: 12) {
                            NormalPictogram(kind: .phone, color: NormalColor.text)
                            Text(callNote).font(NormalFont.body).foregroundStyle(NormalColor.text)
                            Spacer()
                            NormalButton(title: "Change in Settings", small: true) {
                                NotificationCenter.default.post(name: .eqxOpenSettings, object: nil)
                            }
                        }
                        .padding(.horizontal, 10)
                        .frame(height: 44)
                        .overlay(Rectangle().strokeBorder(NormalColor.faint, lineWidth: 1))
                        .padding(.bottom, 6)
                    }

                    if store.apps.isEmpty {
                        HStack {
                            Text("No apps are playing audio right now.")
                                .font(NormalFont.body).foregroundStyle(NormalColor.dim)
                            Spacer()
                        }
                        .padding(18)
                    } else {
                        ForEach(store.apps) { app in
                            appRow(app, inCall: store.callsBypass && callKeys.contains(app.key))
                        }
                    }

                    appSoundsSection
                        .padding(.top, 14)
                }
                .padding(.horizontal, max(8, inset - 10))
                .padding(.vertical, 10)
            }
        }
        .onAppear {
            if ui.selectedAppKey == nil { ui.selectedAppKey = store.apps.first?.key }
        }
    }

    private func appRow(_ app: AppInfo, inCall: Bool) -> some View {
        let sel = ui.selectedAppKey == app.key
        let pct = Int((app.gain * 100.0).rounded())
        let muted = !inCall && app.controlled && pct == 0
        let boost = !inCall && pct > 100
        let lvlFrac: Double = app.running && !muted && !inCall ? min(max((store.peakOutL + 60.0) / 60.0 * min(app.gain, 1.5), 0), 1) : 0

        return HStack(spacing: 16) {
            Image(nsImage: store.icon(for: app))
                .resizable()
                .frame(width: 34, height: 34)
                .opacity(muted || inCall ? 0.4 : 1)

            VStack(alignment: .leading, spacing: 2) {
                NormalMarquee(text: app.label, font: NormalFont.body, color: sel ? NormalColor.param(.blue) : NormalColor.text)
                HStack(spacing: 8) {
                    if inCall {
                        Text("In a call, unprocessed").font(NormalFont.body).foregroundStyle(NormalColor.mid)
                    } else if muted {
                        Text("Muted").font(NormalFont.body).foregroundStyle(NormalColor.mid)
                    } else if app.running {
                        NormalLed(on: true)
                        Text("Playing").font(NormalFont.body).foregroundStyle(NormalColor.mid)
                    } else {
                        Text("Not playing").font(NormalFont.body).foregroundStyle(NormalColor.dim)
                    }
                }
            }
            .frame(width: 170, alignment: .leading)

            if !narrow {
                let lit = Int((lvlFrac * 10.0).rounded())
                HStack(spacing: 1) {
                    ForEach(0..<10, id: \.self) { i in
                        Rectangle()
                            .fill(i < lit ? (i >= 9 ? NormalColor.over : NormalColor.text) : NormalColor.meterOff)
                            .frame(maxWidth: .infinity)
                            .frame(height: 10)
                    }
                }
                .frame(width: 60)
            }

            NormalSegmentedSlider(
                segments: 40,
                fraction: Double(pct) / 200.0,
                color: NormalColor.text,
                height: 16,
                tickAtIndex: 19,
                amberFromIndex: 20,
                muted: muted,
                disabled: inCall,
                onBeginUndo: { ui.selectedAppKey = app.key },
                onChangeFraction: { t in
                    let stepped = (t * 40.0).rounded() * 5.0 / 100.0
                    store.setAppVolume(key: app.key, gain: stepped.clamped(to: 0...2.0))
                },
                onReset: {
                    store.clearApp(key: app.key)
                }
            )

            HStack {
                Spacer()
                NormalValueControl(
                    displayText: "\(pct)%",
                    editInitialText: "\(pct)",
                    color: sel ? NormalColor.param(.orange) : (muted ? NormalColor.dim : NormalColor.text),
                    disabled: inCall,
                    onBeginUndo: { ui.selectedAppKey = app.key },
                    onDeltaSteps: { steps in
                        let next = (Double(pct) + steps * 5.0).clamped(to: 0...200) / 100.0
                        store.setAppVolume(key: app.key, gain: next)
                    },
                    onCommitNumber: { v in
                        store.setAppVolume(key: app.key, gain: v.clamped(to: 0...200) / 100.0)
                    },
                    onReset: {
                        store.clearApp(key: app.key)
                    }
                )
            }
            .frame(width: 74)

            Group {
                if boost { boostTag } else { Color.clear }
            }
            .frame(width: 52, alignment: .leading)

            NormalButton(
                title: "Mute",
                isOn: muted,
                hasLed: true,
                ledOn: muted,
                disabled: inCall,
                helpText: inCall ? "Unavailable while in a call (unprocessed)" : ""
            ) {
                ui.selectedAppKey = app.key
                store.toggleAppMute(app)
            }
            .accessibilityLabel("Mute \(app.label)")
            .accessibilityValue(muted ? "Muted" : "Unmuted")

            NormalButton(
                title: narrow ? "100%" : "Reset to 100%",
                disabled: inCall || (pct == 100 && !app.controlled),
                helpText: inCall ? "Unavailable while in a call (unprocessed)" : ""
            ) {
                ui.selectedAppKey = app.key
                store.clearApp(key: app.key)
            }
            .accessibilityLabel("Reset \(app.label) volume to 100%")
        }
        .padding(.horizontal, 10)
        .frame(height: 66)
        .background(sel ? NormalColor.sel : Color.clear)
        .contentShape(Rectangle())
        .onTapGesture { ui.selectedAppKey = app.key }
    }

    private var boostTag: some View {
        Text("Boost")
            .font(NormalFont.body)
            .foregroundStyle(NormalColor.canvas)
            .padding(.horizontal, 6)
            .padding(.vertical, 1)
            .background(NormalColor.over)
    }

    // MARK: - Per-app sound

    private var appSoundsSection: some View {
        VStack(alignment: .leading, spacing: 6) {
            NormalSectionHeader("Per-app sound")
                .padding(.horizontal, 10)

            if store.appSounds.isEmpty {
                HStack {
                    Text("No per-app sound yet. Switch presets automatically when an app plays or comes to the front.")
                        .font(NormalFont.body)
                        .foregroundStyle(NormalColor.dim)
                    Spacer()
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
            } else {
                VStack(spacing: 2) {
                    ForEach(store.appSounds) { sound in
                        appSoundRow(sound)
                    }
                }
            }

            addAppSoundRow
                .padding(.top, 4)
        }
    }

    private func appSoundRow(_ sound: AppSound) -> some View {
        let resolved = resolveApp(bundleId: sound.bundle_id)
        return VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 12) {
                Image(nsImage: resolved.icon)
                    .resizable()
                    .frame(width: 26, height: 26)

                VStack(alignment: .leading, spacing: 2) {
                    NormalMarquee(text: resolved.name, font: NormalFont.body, color: NormalColor.text)
                    Text(sound.bundle_id)
                        .font(NormalFont.body)
                        .foregroundStyle(NormalColor.dim)
                        .lineLimit(1)
                }
                .frame(minWidth: 140, maxWidth: .infinity, alignment: .leading)

                if !narrow {
                    soundMetaCells(sound)
                }

                NormalButton(title: "Remove", small: true) {
                    store.removeAppSound(bundleId: sound.bundle_id)
                }
                .accessibilityLabel("Remove per-app sound for \(resolved.name)")
            }

            if narrow {
                HStack(spacing: 12) {
                    soundMetaCells(sound)
                    Spacer(minLength: 0)
                }
                .padding(.leading, 38)
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .overlay(Rectangle().strokeBorder(NormalColor.line, lineWidth: 1))
    }

    @ViewBuilder
    private func soundMetaCells(_ sound: AppSound) -> some View {
        HStack(spacing: 5) {
            Text("EQ")
                .font(NormalFont.body)
                .foregroundStyle(NormalColor.dim)
            Text(sound.preset ?? "None")
                .font(NormalFont.body)
                .foregroundStyle(sound.preset != nil ? NormalColor.text : NormalColor.dim)
                .lineLimit(1)
        }
        .frame(width: narrow ? 110 : 140, alignment: .leading)

        HStack(spacing: 5) {
            Text("FX")
                .font(NormalFont.body)
                .foregroundStyle(NormalColor.dim)
            Text(sound.fx_preset ?? "None")
                .font(NormalFont.body)
                .foregroundStyle(sound.fx_preset != nil ? NormalColor.text : NormalColor.dim)
                .lineLimit(1)
        }
        .frame(width: narrow ? 110 : 140, alignment: .leading)

        Text(sound.trigger == .frontmost ? "Frontmost" : "Playing")
            .font(NormalFont.body)
            .foregroundStyle(NormalColor.mid)
            .padding(.horizontal, 6)
            .padding(.vertical, 1)
            .overlay(Rectangle().strokeBorder(NormalColor.faint, lineWidth: 1))
            .frame(width: 82, alignment: .leading)
    }

    private var addAppSoundRow: some View {
        let trimmedBundleId = soundBundleId.trimmingCharacters(in: .whitespacesAndNewlines)
        return Group {
            if narrow {
                VStack(alignment: .leading, spacing: 8) {
                    HStack(spacing: 8) {
                        soundAppPicker
                        soundBundleField
                    }
                    HStack(spacing: 8) {
                        soundPresetMenu(kind: .eq, selection: $soundEqPreset)
                        soundPresetMenu(kind: .fx, selection: $soundFxPreset)
                        soundTriggerMenu
                        Spacer(minLength: 4)
                        addAppSoundButton(bundleId: trimmedBundleId)
                    }
                }
            } else {
                HStack(spacing: 8) {
                    soundAppPicker
                    soundBundleField
                    soundPresetMenu(kind: .eq, selection: $soundEqPreset)
                    soundPresetMenu(kind: .fx, selection: $soundFxPreset)
                    soundTriggerMenu
                    addAppSoundButton(bundleId: trimmedBundleId)
                }
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .overlay(Rectangle().strokeBorder(NormalColor.faint, lineWidth: 1))
    }

    private var soundAppPicker: some View {
        let matched = store.apps.first(where: { $0.key == soundBundleId })
        return NormalMenuButton(width: narrow ? 136 : 156, small: true, helpText: "Pick an app from the running apps list") {
            if store.apps.isEmpty {
                Text("No apps running")
            } else {
                ForEach(store.apps) { app in
                    NormalMenuOption(
                        title: app.label,
                        note: app.display_name.isEmpty ? nil : app.key,
                        isSelected: soundBundleId == app.key
                    ) {
                        soundBundleId = app.key
                    }
                }
            }
        } label: {
            NormalMarquee(
                text: matched?.label ?? "Pick app…",
                font: NormalFont.body,
                color: matched != nil ? NormalColor.text : NormalColor.mid
            )
        }
        .accessibilityLabel("Choose app")
        .accessibilityValue(matched?.label ?? "None")
    }

    private var soundBundleField: some View {
        TextField("Bundle ID (e.g. com.spotify.client)", text: $soundBundleId)
            .textFieldStyle(.plain)
            .font(NormalFont.body)
            .foregroundStyle(NormalColor.text)
            .padding(.horizontal, 8)
            .frame(height: 22)
            .frame(minWidth: 140, maxWidth: .infinity)
            .background(NormalColor.canvas)
            .overlay(Rectangle().strokeBorder(NormalColor.faint, lineWidth: 1))
            .accessibilityLabel("App bundle ID")
    }

    private func soundPresetMenu(kind: PresetKind, selection: Binding<String?>) -> some View {
        let tag = kind == .fx ? "FX" : "EQ"
        let current = selection.wrappedValue
        let yours = store.userPresetsList(for: kind)
        let builtIn = store.builtinPresetsList(for: kind)
        return NormalMenuButton(width: narrow ? 120 : 142, small: true, helpText: "Optional \(tag) preset to apply") {
            NormalMenuOption(title: "No \(tag) change", isSelected: current == nil) {
                selection.wrappedValue = nil
            }
            if !yours.isEmpty {
                Section(kind == .fx ? "Your effect presets" : "Your EQ presets") {
                    ForEach(yours, id: \.self) { name in
                        NormalMenuOption(title: name, note: store.presetNote(name, kind: kind), isSelected: name == current) {
                            selection.wrappedValue = name
                        }
                    }
                }
            }
            if !builtIn.isEmpty {
                Section("Built in") {
                    ForEach(builtIn, id: \.self) { name in
                        NormalMenuOption(title: name, note: store.presetNote(name, kind: kind), isSelected: name == current) {
                            selection.wrappedValue = name
                        }
                    }
                }
            }
        } label: {
            HStack(spacing: 4) {
                Text(tag)
                    .font(NormalFont.body)
                    .foregroundStyle(NormalColor.dim)
                NormalMarquee(
                    text: current ?? "None",
                    font: NormalFont.body,
                    color: current != nil ? NormalColor.text : NormalColor.dim
                )
            }
        }
        .accessibilityLabel(kind == .fx ? "Effect preset for app" : "EQ preset for app")
        .accessibilityValue(current ?? "None")
    }

    private var soundTriggerMenu: some View {
        let label = soundTrigger == .frontmost ? "Frontmost" : "Playing"
        return NormalMenuButton(width: 96, small: true, helpText: "When this app's sound switches in") {
            NormalMenuOption(title: "Playing", isSelected: soundTrigger == .playing) {
                soundTrigger = .playing
            }
            NormalMenuOption(title: "Frontmost", isSelected: soundTrigger == .frontmost) {
                soundTrigger = .frontmost
            }
        } label: {
            Text(label)
                .font(NormalFont.body)
                .foregroundStyle(NormalColor.text)
                .lineLimit(1)
            Spacer(minLength: 0)
        }
        .accessibilityLabel("When to switch")
        .accessibilityValue(label)
    }

    private func addAppSoundButton(bundleId: String) -> some View {
        NormalButton(title: "Add", small: true, disabled: bundleId.isEmpty) {
            guard !bundleId.isEmpty else { return }
            store.addAppSound(AppSound(
                bundle_id: bundleId,
                preset: soundEqPreset,
                fx_preset: soundFxPreset,
                trigger: soundTrigger
            ))
            soundBundleId = ""
            soundEqPreset = nil
            soundFxPreset = nil
        }
        .accessibilityLabel("Add per-app sound")
    }

    private func resolveApp(bundleId: String) -> (name: String, icon: NSImage) {
        if let app = store.apps.first(where: { $0.key == bundleId }) {
            return (app.label, store.icon(for: app))
        }
        if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleId) {
            let bundle = Bundle(url: url)
            let name = (bundle?.localizedInfoDictionary?["CFBundleDisplayName"] as? String)
                ?? (bundle?.infoDictionary?["CFBundleDisplayName"] as? String)
                ?? (bundle?.infoDictionary?["CFBundleName"] as? String)
                ?? url.deletingPathExtension().lastPathComponent
            let icon = NSWorkspace.shared.icon(forFile: url.path)
            return (name, icon)
        }
        let fallbackIcon = NSImage(systemSymbolName: "app", accessibilityDescription: nil) ?? NSImage()
        return (bundleId, fallbackIcon)
    }
}
