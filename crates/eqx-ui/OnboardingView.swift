import SwiftUI

struct OnboardingView: View {
    @Bindable var store: EqxStore
    var onDone: () -> Void

    @State private var prefs = UiPrefs.shared

    var body: some View {
        let permOk = store.engine.state != .no_permission

        VStack(alignment: .leading, spacing: 16) {
            VStack(alignment: .leading, spacing: 4) {
                Text("Set up eqx")
                    .font(.title2.weight(.semibold))
                Text("Four steps. You can change all of them later.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }

            NativeCard {
                stepRow(
                    number: 1,
                    title: "Interface",
                    subtitle: prefs.uiStyle.summary
                ) {
                    Picker("Interface style", selection: Binding(
                        get: { prefs.uiStyle },
                        set: { style in
                            guard prefs.uiStyle != style else { return }
                            prefs.setUiStyle(style)
                            DispatchQueue.main.async {
                                NotificationCenter.default.post(name: .eqxShowOnboarding, object: nil)
                            }
                        }
                    )) {
                        ForEach(UiStyle.allCases, id: \.self) { style in
                            Text(style.displayName).tag(style)
                        }
                    }
                    .labelsHidden()
                    .pickerStyle(.segmented)
                    .frame(width: 210)
                    .accessibilityLabel("Interface style")
                }

                NativeRowDivider()

                stepRow(
                    number: 2,
                    title: "Let eqx hear system audio",
                    subtitle: permOk ? "Allowed" : "Not allowed yet"
                ) {
                    if permOk {
                        Label("Done", systemImage: "checkmark.circle.fill")
                            .font(.callout.weight(.medium))
                            .foregroundStyle(NativeColors.accent())
                            .accessibilityLabel("System audio permission allowed")
                    } else {
                        Button("Open System Settings") {
                            store.perform(.openPrivacySettings)
                        }
                        .accessibilityLabel("Open System Settings for system audio permission")
                    }
                }

                NativeRowDivider()

                stepRow(
                    number: 3,
                    title: "Your headphones",
                    subtitle: store.settings.correction.map { "\($0.name) correction" } ?? "No correction yet"
                ) {
                    Button("Choose…") {
                        onDone()
                        NotificationCenter.default.post(name: .eqxSelectPage, object: Page.headphones)
                    }
                    .accessibilityLabel("Choose headphones or correction")
                }

                NativeRowDivider()

                stepRow(
                    number: 4,
                    title: "Start at login",
                    subtitle: store.startAtLogin ? "On" : "Off"
                ) {
                    Toggle("Start at login", isOn: Binding(
                        get: { store.startAtLogin },
                        set: { store.setStartAtLogin($0) }
                    ))
                    .labelsHidden()
                    .toggleStyle(.switch)
                    .accessibilityLabel("Start at login")
                }
            }

            HStack {
                Spacer()
                Button("Done", action: onDone)
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 560)
        .tint(NativeColors.accent())
    }

    private func stepRow<Action: View>(
        number: Int,
        title: String,
        subtitle: String,
        @ViewBuilder action: @escaping () -> Action
    ) -> some View {
        NativeRow {
            Text("\(number)")
                .font(.caption.weight(.semibold))
                .monospacedDigit()
                .foregroundStyle(.secondary)
                .frame(width: 20, height: 20)
                .background(Color(nsColor: .quaternarySystemFill), in: Circle())
                .accessibilityHidden(true)

            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .font(.body.weight(.medium))
                Text(subtitle)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity, alignment: .leading)

            action()
        }
    }
}
