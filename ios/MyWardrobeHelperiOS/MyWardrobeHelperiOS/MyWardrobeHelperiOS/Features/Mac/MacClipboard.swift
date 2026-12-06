#if os(macOS)
import AppKit

enum MacClipboard {
    @MainActor
    static func copy(_ text: String, to pasteboard: NSPasteboard) {
        pasteboard.clearContents()
        pasteboard.setString(text, forType: .string)
    }
}
#endif
