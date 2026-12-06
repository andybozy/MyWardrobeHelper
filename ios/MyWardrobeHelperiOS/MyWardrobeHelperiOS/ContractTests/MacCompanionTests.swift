#if os(macOS)
import AppKit
import SwiftUI
import XCTest

final class MacCompanionTests: XCTestCase {
    @MainActor
    func testNativeWindowHostsTheSharedContentWithUsableMinimumSize() {
        _ = NSApplication.shared
        let scene = MacCompanionScene { Text("Wardrobe fixture") }
        let host = NSHostingView(rootView: scene.windowContent)
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 940, height: 680),
            styleMask: [.titled, .closable, .resizable],
            backing: .buffered,
            defer: true
        )
        window.isReleasedWhenClosed = false
        defer { window.close() }

        window.title = MacCompanionScene<Text>.title
        window.contentView = host
        host.layoutSubtreeIfNeeded()

        XCTAssertEqual(window.title, "MyWardrobeHelper")
        XCTAssertGreaterThanOrEqual(host.fittingSize.width, 680)
        XCTAssertGreaterThanOrEqual(host.fittingSize.height, 480)
    }

    @MainActor
    func testCommandNumberKeysRouteToTheCorrespondingSection() throws {
        _ = NSApplication.shared
        let menu = NSMenu()
        var section = CompanionSection.connection
        let selection = Binding(get: { section }, set: { section = $0 })

        let targets = CompanionSection.allCases.map { destination in
            let target = MenuAction { destination.activate(in: selection) }
            let item = NSMenuItem(
                title: destination.title,
                action: #selector(MenuAction.activate),
                keyEquivalent: String(destination.shortcut)
            )
            item.keyEquivalentModifierMask = .command
            item.target = target
            menu.addItem(item)
            return target
        }
        let shortcuts: [(String, UInt16, CompanionSection)] = [
            ("2", 19, .items), ("3", 20, .tags), ("1", 18, .connection)
        ]
        try withExtendedLifetime(targets) {
            for (key, keyCode, expected) in shortcuts {
                let event = try XCTUnwrap(NSEvent.keyEvent(
                    with: .keyDown,
                    location: .zero,
                    modifierFlags: .command,
                    timestamp: 0,
                    windowNumber: 0,
                    context: nil,
                    characters: key,
                    charactersIgnoringModifiers: key,
                    isARepeat: false,
                    keyCode: keyCode
                ))
                XCTAssertTrue(menu.performKeyEquivalent(with: event))
                XCTAssertEqual(section, expected)
            }
        }
    }

    @MainActor
    func testCopyReplacesTextOnTheSuppliedPasteboard() {
        let pasteboard = NSPasteboard.withUniqueName()
        defer { pasteboard.releaseGlobally() }

        MacClipboard.copy("Synthetic bootstrap prompt", to: pasteboard)
        XCTAssertEqual(pasteboard.string(forType: .string), "Synthetic bootstrap prompt")

        MacClipboard.copy("Replacement prompt", to: pasteboard)
        XCTAssertEqual(pasteboard.string(forType: .string), "Replacement prompt")
    }
}

@MainActor
private final class MenuAction: NSObject {
    private let action: () -> Void

    init(_ action: @escaping () -> Void) {
        self.action = action
    }

    @objc func activate() {
        action()
    }
}
#endif
