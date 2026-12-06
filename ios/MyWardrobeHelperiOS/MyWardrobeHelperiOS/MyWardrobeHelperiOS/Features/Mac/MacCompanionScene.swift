import SwiftUI

enum CompanionSection: CaseIterable, Hashable {
    case connection
    case items
    case tags

    #if os(macOS)
    var title: String {
        switch self {
        case .connection: "Connection"
        case .items: "Items"
        case .tags: "Tags"
        }
    }

    var shortcut: Character {
        switch self {
        case .connection: "1"
        case .items: "2"
        case .tags: "3"
        }
    }

    @MainActor
    func activate(in selection: Binding<Self>?) {
        selection?.wrappedValue = self
    }
    #endif
}

#if os(macOS)
struct MacCompanionScene<Content: View>: Scene {
    static var title: String { "MyWardrobeHelper" }

    private let content: Content

    init(@ViewBuilder content: () -> Content) {
        self.content = content()
    }

    var body: some Scene {
        Window(Self.title, id: "wardrobe") {
            windowContent
        }
        .defaultSize(width: 940, height: 680)
        .commands {
            MacCompanionCommands()
        }
    }

    var windowContent: some View {
        content.frame(minWidth: 680, minHeight: 480)
    }
}

private struct MacCompanionCommands: Commands {
    @FocusedValue(\.companionSection) private var selection

    var body: some Commands {
        CommandMenu("Go") {
            ForEach(CompanionSection.allCases, id: \.self) { section in
                Button(section.title) {
                    section.activate(in: selection)
                }
                .keyboardShortcut(KeyEquivalent(section.shortcut), modifiers: .command)
                .disabled(selection == nil)
            }
        }
    }
}

private struct CompanionSectionKey: FocusedValueKey {
    typealias Value = Binding<CompanionSection>
}

extension FocusedValues {
    var companionSection: Binding<CompanionSection>? {
        get { self[CompanionSectionKey.self] }
        set { self[CompanionSectionKey.self] = newValue }
    }
}
#endif
