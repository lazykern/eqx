import SwiftUI

struct OnboardingView: View {
    @Bindable var store: EqxStore
    var onDone: () -> Void
    @State private var step = 0
    @State private var query = ""
    @State private var prefs = UiPrefs.shared

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Group {
                switch step {
                case 0: welcome
                case 1: interfaceStep
                case 2: headphones
                default: sound
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .padding(24)
            Divider()
            HStack {
                Text("Step \(step + 1) of 4").font(.caption).foregroundStyle(.secondary)
                Spacer()
                if step > 0 { Button("Back") { step -= 1 } }
                Button(step == 3 ? "Done" : "Continue") {
                    if step == 3 { onDone() } else { step += 1 }
                }
                .keyboardShortcut(.defaultAction)
            }
            .padding(16)
        }
        .frame(width: 560, height: 460)
        .onAppear { query = HeadphoneNames.queries(for: store.currentOutputName).first ?? "" }
    }

    private var welcome: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Welcome to eqx").font(.largeTitle.weight(.semibold))
            Text("eqx changes how everything on your Mac sounds: music, videos and calls.")
                .font(.title3)
            VStack(alignment: .leading, spacing: 10) {
                point("slider.vertical.3", "Sound", "Pick a style like Bass boost or Vocal, or shape it yourself.")
                point("headphones", "Headphone correction (optional)", "Even out your headphones' built-in coloration using measurements of thousands of models.")
                point("menubar.rectangle", "Menu bar", "Everyday controls live in the menu bar.")
            }
            .padding(.top, 8)
            if !store.connected {
                Label("eqx isn't running yet. Start it from the menu bar, then continue.", systemImage: "exclamationmark.triangle")
                    .foregroundStyle(Palette.warning)
            }
        }
    }

    private func point(_ symbol: String, _ title: String, _ text: String) -> some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: symbol).font(.title2).frame(width: 30).foregroundStyle(Palette.accent)
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.headline)
                Text(text).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private var interfaceStep: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Choose your interface").font(.title2.weight(.semibold))
            Text("Pick the style you prefer. You can switch any time in Settings.")
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            VStack(spacing: 8) {
                ForEach(UiStyle.allCases, id: \.self) { style in
                    let selected = prefs.uiStyle == style
                    Button {
                        if prefs.uiStyle != style {
                            prefs.setUiStyle(style)
                            DispatchQueue.main.async {
                                NotificationCenter.default.post(name: .eqxShowOnboarding, object: nil)
                            }
                        }
                    } label: {
                        HStack(spacing: 12) {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(style.displayName).font(.headline)
                                Text(style.summary).font(.callout).foregroundStyle(.secondary)
                            }
                            Spacer()
                            if selected {
                                Image(systemName: "checkmark.circle.fill")
                                    .foregroundStyle(Palette.accent)
                            }
                        }
                        .padding(12)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(
                            RoundedRectangle(cornerRadius: 8)
                                .fill(selected ? Palette.accent.opacity(0.12) : Color.secondary.opacity(0.08))
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: 8)
                                .strokeBorder(selected ? Palette.accent : Color.secondary.opacity(0.25), lineWidth: selected ? 1.5 : 1)
                        )
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.top, 4)
        }
    }

    private var headphones: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Correct for your headphones? (optional)").font(.title2.weight(.semibold))
            Text("eqx can even out your headphones' built-in tuning using lab measurements of thousands of models. Many people find it clearer and more natural; some prefer their headphones as they are. You can turn it off any time.")
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            Text("Right now: **\(store.currentOutputName)**")
            if let c = store.settings.correction {
                Label("Using correction “\(c.name)”", systemImage: "checkmark.circle.fill").foregroundStyle(Palette.accent)
            }
            if store.currentOutputUid.contains("BuiltIn") && store.settings.correction == nil {
                Text("Wired headphones can't be identified automatically. Type the model to search.")
                    .font(.callout).foregroundStyle(.secondary)
            }
            HStack {
                TextField("Search headphones", text: $query)
                    .textFieldStyle(.roundedBorder)
                    .onSubmit { store.searchAutoEq(query) }
                Button("Search") { store.searchAutoEq(query) }
                if store.autoEqSearching { ProgressView().controlSize(.small) }
            }
            List(store.autoEqHits.prefix(20)) { hit in
                HStack {
                    VStack(alignment: .leading) {
                        Text(hit.name)
                        Text("Measured by \(hit.source)").font(.caption).foregroundStyle(.secondary)
                    }
                    Spacer()
                    if store.settings.correction?.name == hit.name {
                        Image(systemName: "checkmark").foregroundStyle(Palette.accent)
                    } else {
                        Button("Use") { store.applyAutoEq(hit) }.disabled(store.autoEqApplying != nil)
                    }
                }
            }
            .frame(minHeight: 120)
            Text("Using speakers, or can't find yours? Skip this step; you can do it later under Headphones & Outputs.")
                .font(.caption).foregroundStyle(.secondary)
        }
    }

    private var sound: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Pick a sound").font(.title2.weight(.semibold))
            Text("You can change this any time from the menu bar.").foregroundStyle(.secondary)
            let picks = Array((store.eqPresets.isEmpty ? BuiltinPresets.eqBuiltins : store.eqPresets).prefix(12))
            PresetTiles(store: store, names: picks)
        }
    }
}
