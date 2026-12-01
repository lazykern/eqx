import AppKit
import SwiftUI

struct PopoverView: View {
    @Bindable var store: EqxStore
    var onOpenStudio: () -> Void

    private func rmsDb(_ lin: Double) -> Double {
        lin <= 1e-7 ? -90.0 : 20.0 * log10(lin)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 11) {
            headerRow

            EqCanvasView(store: store, dbRange: 18.0, showSpectrum: true, interactive: false)
                .frame(height: 82)

            compactMetersRow
            outputRow
            preampBlock

            if !store.apps.isEmpty {
                appsBlock
            }
        }
        .padding(14)
        .frame(width: 382)
        .background(StudioTheme.bg)
        .preferredColorScheme(.dark)
    }

    private var headerRow: some View {
        HStack(spacing: 8) {
            Button {
                store.mutate { $0.bypass.toggle() }
            } label: {
                HStack(spacing: 6) {
                    Circle()
                        .fill(store.status == nil ? StudioTheme.coral : (store.settings.bypass ? StudioTheme.textMuted : StudioTheme.emerald))
                        .frame(width: 8, height: 8)
                    Text(store.settings.bypass ? "Bypassed" : "eqx Active")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(StudioTheme.textPrimary)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 5)
                .background(
                    Capsule().fill(store.settings.bypass ? StudioTheme.surface : StudioTheme.emerald.opacity(0.15))
                )
                .overlay(
                    Capsule().stroke(store.settings.bypass ? StudioTheme.border : StudioTheme.emerald.opacity(0.45), lineWidth: 1)
                )
            }
            .buttonStyle(.plain)

            Spacer()

            Menu {
                ForEach(store.presets, id: \.self) { p in
                    Button(p) { store.loadPreset(p) }
                }
            } label: {
                HStack(spacing: 4) {
                    Image(systemName: "slider.horizontal.3").font(.system(size: 10))
                    Text(store.status?.active_preset.isEmpty == false ? (store.status?.active_preset ?? "Preset") : "Preset")
                        .lineLimit(1)
                }
                .font(.system(size: 11, weight: .medium))
                .foregroundStyle(StudioTheme.textPrimary)
                .padding(.horizontal, 8)
                .padding(.vertical, 4)
                .background(StudioTheme.surface, in: Capsule())
                .overlay(Capsule().stroke(StudioTheme.border, lineWidth: 1))
            }
            .menuStyle(.borderlessButton)
            .frame(maxWidth: 130)

            Button {
                onOpenStudio()
            } label: {
                Image(systemName: "macwindow.badge.plus")
                    .font(.system(size: 12))
                    .foregroundStyle(StudioTheme.cyan)
                    .padding(6)
                    .background(StudioTheme.surface, in: Circle())
                    .overlay(Circle().stroke(StudioTheme.border, lineWidth: 1))
            }
            .buttonStyle(.plain)
            .help("Open Studio Window")

            Button {
                NSApp.terminate(nil)
            } label: {
                Image(systemName: "power")
                    .font(.system(size: 11.5))
                    .foregroundStyle(StudioTheme.textSecondary)
                    .padding(6)
                    .background(StudioTheme.surface, in: Circle())
                    .overlay(Circle().stroke(StudioTheme.border, lineWidth: 1))
            }
            .buttonStyle(.plain)
            .help("Quit eqx-ui")
        }
    }

    private var compactMetersRow: some View {
        let outL = rmsDb(store.status?.out_l_rms ?? 0)
        let outR = rmsDb(store.status?.out_r_rms ?? 0)
        let lFrac = CGFloat(min(max((outL + 60.0) / 60.0, 0.0), 1.0))
        let rFrac = CGFloat(min(max((outR + 60.0) / 60.0, 0.0), 1.0))
        return HStack(spacing: 8) {
            Text("OUT")
                .font(.system(size: 9, weight: .bold, design: .monospaced))
                .foregroundStyle(StudioTheme.textMuted)
            VStack(spacing: 3) {
                GeometryReader { g in
                    ZStack(alignment: .leading) {
                        Capsule().fill(StudioTheme.canvasBg)
                        Capsule().fill(outL > -2 ? StudioTheme.coral : StudioTheme.cyan).frame(width: g.size.width * lFrac)
                    }
                }.frame(height: 3.5)
                GeometryReader { g in
                    ZStack(alignment: .leading) {
                        Capsule().fill(StudioTheme.canvasBg)
                        Capsule().fill(outR > -2 ? StudioTheme.coral : StudioTheme.cyan).frame(width: g.size.width * rFrac)
                    }
                }.frame(height: 3.5)
            }
            Text(String(format: "%.1f dB", max(outL, outR)))
                .font(.system(size: 9.5, design: .monospaced))
                .foregroundStyle(StudioTheme.textSecondary)
                .frame(width: 50, alignment: .trailing)
        }
    }

    private var outputRow: some View {
        HStack(spacing: 8) {
            Image(systemName: "hifispeaker.fill")
                .font(.system(size: 11))
                .foregroundStyle(StudioTheme.cyan)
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
                HStack {
                    Text(store.outputs.first(where: { $0.is_default })?.name ?? "No Output Device")
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(StudioTheme.textPrimary)
                        .lineLimit(1)
                    Spacer()
                    Image(systemName: "chevron.up.chevron.down")
                        .font(.system(size: 9))
                        .foregroundStyle(StudioTheme.textMuted)
                }
            }
            .menuStyle(.borderlessButton)
        }
        .studioCard(cornerRadius: 9, padding: 8)
    }

    private var preampBlock: some View {
        VStack(spacing: 6) {
            HStack {
                Text("Preamp")
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(StudioTheme.textSecondary)
                Spacer()
                Toggle("Auto", isOn: Binding(
                    get: { store.settings.auto_preamp },
                    set: { v in store.mutate { $0.auto_preamp = v } }
                ))
                .toggleStyle(.checkbox)
                .font(.system(size: 10.5))
                .foregroundStyle(StudioTheme.textSecondary)
                Text(String(format: "%+.1f dB", BiquadEval.effectivePreampDb(store.settings, sampleRate: store.status?.sample_rate ?? 48_000)))
                    .font(.system(size: 11, weight: .semibold, design: .monospaced))
                    .foregroundStyle(StudioTheme.cyan)
                    .frame(width: 56, alignment: .trailing)
            }
            StudioHorizontalSlider(
                value: store.settings.preamp_db,
                range: -24...12,
                defaultValue: 0,
                bipolar: true,
                accent: StudioTheme.cyan,
                height: 14,
                onBeginEdit: { store.beginUndoGroup() },
                onChange: { v in
                    store.mutate({ $0.auto_preamp = false; $0.preamp_db = (v * 2).rounded() / 2 }, recordUndo: false)
                }
            )
        }
        .studioCard(cornerRadius: 9, padding: 9)
    }

    private var appsBlock: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("APPS")
                .font(.system(size: 9.5, weight: .bold))
                .tracking(0.8)
                .foregroundStyle(StudioTheme.textMuted)

            ScrollView {
                VStack(spacing: 6) {
                    ForEach(store.apps) { app in
                        HStack(spacing: 8) {
                            Image(nsImage: store.icon(for: app))
                                .resizable()
                                .frame(width: 20, height: 20)
                                .clipShape(RoundedRectangle(cornerRadius: 4))
                            Circle()
                                .fill(app.running ? StudioTheme.emerald : StudioTheme.textMuted.opacity(0.35))
                                .frame(width: 6, height: 6)
                            Text(app.label)
                                .font(.system(size: 11.5, weight: .medium))
                                .foregroundStyle(StudioTheme.textPrimary)
                                .lineLimit(1)
                                .frame(width: 82, alignment: .leading)
                            StudioHorizontalSlider(
                                value: app.gain,
                                range: 0...2,
                                defaultValue: 1.0,
                                accent: app.gain > 1.02 ? StudioTheme.amber : StudioTheme.cyan,
                                height: 14,
                                onBeginEdit: {},
                                onChange: { g in store.setAppVolume(key: app.key, gain: g) }
                            )
                            Button {
                                store.toggleAppMute(app)
                            } label: {
                                Image(systemName: app.controlled && app.gain == 0 ? "speaker.slash.fill" : "speaker.wave.2.fill")
                                    .font(.system(size: 11))
                                    .foregroundStyle(app.controlled && app.gain == 0 ? StudioTheme.coral : StudioTheme.textSecondary)
                            }
                            .buttonStyle(.plain)
                            Button {
                                store.setAppVolume(key: app.key, gain: 1.0)
                            } label: {
                                Text("\(Int((app.gain * 100).rounded()))%")
                                    .font(.system(size: 10.5, weight: .medium, design: .monospaced))
                                    .foregroundStyle(StudioTheme.textSecondary)
                                    .frame(width: 36, alignment: .trailing)
                            }
                            .buttonStyle(.plain)
                            .help("Reset to 100%")
                        }
                    }
                }
            }
            .frame(maxHeight: 170)
        }
        .studioCard(cornerRadius: 9, padding: 9)
    }
}
