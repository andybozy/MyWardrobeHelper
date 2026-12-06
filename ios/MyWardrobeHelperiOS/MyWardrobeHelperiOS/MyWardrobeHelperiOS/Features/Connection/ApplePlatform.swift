import Foundation
import SwiftUI
import UniformTypeIdentifiers
#if os(macOS)
import AppKit
#elseif os(iOS)
import UIKit
#endif

enum ApplePlatform {
    static var backendURLExample: String {
        if allowsLoopback {
            return "http://127.0.0.1:8787"
        }
        return "https://192.168.1.10:8789"
    }

    static var backendURLHelp: String {
        if allowsLoopback {
            return "For a backend running on this Mac, use http://127.0.0.1:8787. For another server, use its HTTPS URL and verify its CA fingerprint."
        }
        return "Use the server's HTTPS LAN URL and verify its CA fingerprint before pairing."
    }

    static var allowsLoopback: Bool {
        #if os(macOS) || targetEnvironment(simulator)
        true
        #else
        false
        #endif
    }

    @MainActor
    static var deviceName: String {
        #if os(macOS)
        Host.current().localizedName ?? "Mac"
        #elseif os(iOS)
        UIDevice.current.name
        #endif
    }

    @MainActor
    static func copyToClipboard(_ text: String) {
        #if os(macOS)
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        pasteboard.setString(text, forType: .string)
        #elseif os(iOS)
        UIPasteboard.general.string = text
        #endif
    }

    static func sessionTransportLabel(_ kind: String) -> String {
        switch kind {
        case "http": "Local HTTP"
        case "https": "HTTPS"
        default: kind
        }
    }

    #if os(macOS)
    static let analysisPhotoTypes: [UTType] = [.jpeg, .png]
    static let itemMediaTypes: [UTType] = [.jpeg, .png, .heic, .heif, .mpeg4Movie, .quickTimeMovie]
    #endif

    static var destructiveToolbarPlacement: ToolbarItemPlacement {
        #if os(macOS)
        .primaryAction
        #else
        .topBarTrailing
        #endif
    }

    static func canMaintainSession(in phase: ScenePhase) -> Bool {
        phase == .active
    }
}
