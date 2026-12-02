import AppKit
import SwiftUI

enum NativeColors {
    static let amberFill = Color(hex: 0xFFB340)

    static func amberText(for scheme: ColorScheme) -> Color {
        scheme == .light ? Color(hex: 0xA84300) : Color(hex: 0xFFB340)
    }

    static func accent() -> Color { UiPrefs.shared.accentColor }

    static func cardBg(for scheme: ColorScheme) -> Color {
        Color(nsColor: .controlBackgroundColor)
    }

    static func fillBg(for scheme: ColorScheme) -> Color {
        Color(nsColor: .quaternarySystemFill)
    }

    static func selectedBg(for scheme: ColorScheme) -> Color {
        Color(nsColor: .unemphasizedSelectedContentBackgroundColor)
    }

    static func separator(for scheme: ColorScheme) -> Color {
        Color(nsColor: .separatorColor)
    }
}

enum NativeSheet: Identifiable, Equatable {
    case save(PresetKind, thenLoad: String? = nil)
    case unsavedPreset(nextName: String, kind: PresetKind)
    case `import`
    case manage(PresetKind)
    case delete(String, PresetKind)
    case setup
    case about

    var id: String {
        switch self {
        case .save(let k, let thenLoad): return "save-\(k.rawValue)-\(thenLoad ?? "")"
        case .unsavedPreset(let n, let k): return "unsaved-\(k.rawValue)-\(n)"
        case .import: return "import"
        case .manage(let k): return "manage-\(k.rawValue)"
        case .delete(let n, let k): return "del-\(k.rawValue)-\(n)"
        case .setup: return "setup"
        case .about: return "about"
        }
    }
}

@MainActor
@Observable
final class NativeUiState {
    var sidebarCollapsed = false
    var inspectorOpen = false
    var dbRange: Double = 12.0
    var sheet: NativeSheet? = nil
    var importPreview: EqxStore.ApoImportPreview? = nil
    var hudText: String? = nil
    var hudIcon: String = "checkmark"
    var graphicLockHintUntil: Date = .distantPast
    var copiedMessage: String? = nil
    var openTypePickerTrigger = 0

    private var hudTask: Task<Void, Never>? = nil

    func requestLoadPreset(_ name: String, kind: PresetKind, store: EqxStore, afterLoad: (() -> Void)? = nil) {
        if store.isPresetEdited(kind) {
            sheet = .unsavedPreset(nextName: name, kind: kind)
        } else {
            store.loadPreset(name, kind: kind)
            afterLoad?()
        }
    }

    func showHud(_ msg: String, icon: String = "checkmark") {
        hudText = msg
        hudIcon = icon
        hudTask?.cancel()
        hudTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(2.2))
            if !Task.isCancelled { self?.hudText = nil }
        }
    }

    func showLockHint() {
        let target = Date().addingTimeInterval(4.5)
        graphicLockHintUntil = target
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(4.6))
            if let self, self.graphicLockHintUntil <= target {
                self.graphicLockHintUntil = .distantPast
            }
        }
    }
}

// MARK: - Grouped Container Views

struct NativeSectionHeader<Trailing: View>: View {
    var title: String
    @ViewBuilder var trailing: () -> Trailing

    init(_ title: String, @ViewBuilder trailing: @escaping () -> Trailing = { EmptyView() }) {
        self.title = title
        self.trailing = trailing
    }

    var body: some View {
        HStack(spacing: 8) {
            Text(title)
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(.primary)
            Spacer()
            trailing()
        }
        .padding(.horizontal, 10)
        .padding(.top, 18)
        .padding(.bottom, 6)
    }
}

struct NativeCard<Content: View>: View {
    @Environment(\.colorScheme) private var colorScheme
    @ViewBuilder var content: () -> Content

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            content()
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(NativeColors.cardBg(for: colorScheme))
        .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .strokeBorder(NativeColors.separator(for: colorScheme).opacity(0.6), lineWidth: 0.5)
        )
    }
}

struct NativeRowDivider: View {
    @Environment(\.colorScheme) private var colorScheme
    var body: some View {
        Rectangle()
            .fill(NativeColors.separator(for: colorScheme))
            .frame(height: 0.5)
            .padding(.horizontal, 12)
    }
}

struct NativeRow<Content: View>: View {
    @ViewBuilder var content: () -> Content

    var body: some View {
        HStack(spacing: 10) {
            content()
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 9)
        .frame(maxWidth: .infinity, minHeight: 40, alignment: .leading)
    }
}

struct NativeFooterNote: View {
    var text: String
    init(_ text: String) { self.text = text }

    var body: some View {
        Text(text)
            .font(.system(size: 11))
            .foregroundStyle(.secondary)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 12)
            .padding(.top, 7)
    }
}

struct NativeEditableValue: View {
    var displayText: String
    var editInitialText: String
    var color: Color = .secondary
    var width: CGFloat = 72
    var disabled: Bool = false
    var onCommitNumber: (Double) -> Void
    var onReset: () -> Void

    @State private var editing = false
    @State private var draft = ""
    @State private var hovering = false
    @FocusState private var focused: Bool

    var body: some View {
        Group {
            if editing {
                TextField("", text: $draft)
                    .textFieldStyle(.roundedBorder)
                    .font(.system(size: 12).monospacedDigit())
                    .multilineTextAlignment(.trailing)
                    .frame(width: width)
                    .focused($focused)
                    .onSubmit { commit() }
                    .onExitCommand { editing = false }
                    .onChange(of: focused) { _, f in if !f && editing { commit() } }
            } else {
                Text(displayText)
                    .font(.system(size: 13).monospacedDigit())
                    .foregroundStyle(disabled ? Color.secondary.opacity(0.45) : (hovering ? Color.primary : color))
                    .padding(.horizontal, 6)
                    .frame(minWidth: width, minHeight: 24, alignment: .trailing)
                    .background(hovering && !disabled ? Color.primary.opacity(0.06) : Color.clear)
                    .clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
                    .contentShape(Rectangle())
                    .onHover { inside in
                        hovering = inside
                        if !disabled {
                            if inside { NSCursor.iBeam.push() } else { NSCursor.pop() }
                        }
                    }
                    .onTapGesture(count: 2) {
                        guard !disabled else { return }
                        onReset()
                    }
                    .onTapGesture(count: 1) {
                        guard !disabled else { return }
                        beginEditing()
                    }
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(displayText)
                    .accessibilityAddTraits(.isButton)
                    .accessibilityHint("Activate to type a value, or double-click to reset.")
                    .accessibilityAction {
                        guard !disabled else { return }
                        beginEditing()
                    }
                    .help("Click to type. Double-click to reset.")
            }
        }
    }

    private func beginEditing() {
        draft = editInitialText
        editing = true
        Task { focused = true }
    }

    private func commit() {
        editing = false
        if let v = NormalFormat.parseNumber(draft) {
            onCommitNumber(v)
        }
    }
}
