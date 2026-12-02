import SwiftUI

struct TeAppsPage: View {
    @Bindable var store: EqxStore
    @Bindable var ui: TeUiState
    var narrow: Bool
    var wide: Bool

    var body: some View {
        let inset: CGFloat = narrow ? 18 : 24
        let playingCount = store.apps.filter(\.running).count
        let callKeys = Set(store.calls.map(\.key))
        let callNote = store.callsBypass ? StatusNotice.callsNote(store.calls) : nil

        VStack(spacing: 0) {
            // Sub-bar (40px)
            HStack(spacing: 14) {
                Text("Apps").font(TeFont.body).foregroundStyle(TeColor.text)
                Text("\(playingCount) app\(playingCount == 1 ? "" : "s") are playing. Each volume applies before the EQ.")
                    .font(TeFont.body).foregroundStyle(TeColor.mid).lineLimit(1)
                Spacer(minLength: 8)
                HStack(spacing: 8) {
                    boostTag
                    if !narrow {
                        Text("Above 100% is a boost. The limiter keeps it from clipping.")
                            .font(TeFont.body).foregroundStyle(TeColor.mid).lineLimit(1)
                    }
                }
            }
            .padding(.horizontal, inset)
            .frame(height: 40)
            Rectangle().fill(TeColor.line).frame(height: 1)

            ScrollView {
                VStack(spacing: 2) {
                    if let callNote {
                        HStack(spacing: 12) {
                            TePictogram(kind: .phone, color: TeColor.text)
                            Text(callNote).font(TeFont.body).foregroundStyle(TeColor.text)
                            Spacer()
                            TeButton(title: "Change in Settings", small: true) {
                                NotificationCenter.default.post(name: .eqxOpenSettings, object: nil)
                            }
                        }
                        .padding(.horizontal, 10)
                        .frame(height: 44)
                        .overlay(Rectangle().strokeBorder(TeColor.faint, lineWidth: 1))
                        .padding(.bottom, 6)
                    }

                    if store.apps.isEmpty {
                        HStack {
                            Text("No apps are playing audio right now.")
                                .font(TeFont.body).foregroundStyle(TeColor.dim)
                            Spacer()
                        }
                        .padding(18)
                    } else {
                        ForEach(store.apps) { app in
                            appRow(app, inCall: store.callsBypass && callKeys.contains(app.key))
                        }
                    }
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
                TeMarquee(text: app.label, font: TeFont.body, color: sel ? TeColor.param(.blue) : TeColor.text)
                HStack(spacing: 8) {
                    if inCall {
                        Text("In a call, unprocessed").font(TeFont.body).foregroundStyle(TeColor.mid)
                    } else if muted {
                        Text("Muted").font(TeFont.body).foregroundStyle(TeColor.mid)
                    } else if app.running {
                        TeLed(on: true)
                        Text("Playing").font(TeFont.body).foregroundStyle(TeColor.mid)
                    } else {
                        Text("Not playing").font(TeFont.body).foregroundStyle(TeColor.dim)
                    }
                }
            }
            .frame(width: 170, alignment: .leading)

            if !narrow {
                let lit = Int((lvlFrac * 10.0).rounded())
                HStack(spacing: 1) {
                    ForEach(0..<10, id: \.self) { i in
                        Rectangle()
                            .fill(i < lit ? (i >= 9 ? TeColor.over : TeColor.text) : TeColor.meterOff)
                            .frame(maxWidth: .infinity)
                            .frame(height: 10)
                    }
                }
                .frame(width: 60)
            }

            TeSegmentedSlider(
                segments: 40,
                fraction: Double(pct) / 200.0,
                color: TeColor.text,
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
                TeValueControl(
                    displayText: "\(pct)%",
                    editInitialText: "\(pct)",
                    color: sel ? TeColor.param(.orange) : (muted ? TeColor.dim : TeColor.text),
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

            TeButton(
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

            TeButton(
                title: narrow ? "100%" : "Reset to 100%",
                disabled: inCall || (pct == 100 && !app.controlled),
                helpText: inCall ? "Unavailable while in a call (unprocessed)" : ""
            ) {
                ui.selectedAppKey = app.key
                store.clearApp(key: app.key)
            }
        }
        .padding(.horizontal, 10)
        .frame(height: 66)
        .background(sel ? TeColor.sel : Color.clear)
        .contentShape(Rectangle())
        .onTapGesture { ui.selectedAppKey = app.key }
    }

    private var boostTag: some View {
        Text("Boost")
            .font(TeFont.body)
            .foregroundStyle(TeColor.canvas)
            .padding(.horizontal, 6)
            .padding(.vertical, 1)
            .background(TeColor.over)
    }
}
