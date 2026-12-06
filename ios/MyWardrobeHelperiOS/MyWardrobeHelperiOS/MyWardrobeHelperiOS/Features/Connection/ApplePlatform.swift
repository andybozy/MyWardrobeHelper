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
        return "https://192.168.1.10:8787"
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
    private static let analysisPhotoByteLimit = 20 * 1024 * 1024

    static func analysisPhoto(at url: URL) throws -> PendingMediaUpload {
        let granted = url.startAccessingSecurityScopedResource()
        defer {
            if granted { url.stopAccessingSecurityScopedResource() }
        }

        let resources = try url.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey])
        guard resources.isRegularFile == true,
              let type = UTType(filenameExtension: url.pathExtension),
              analysisPhotoTypes.contains(type),
              let mime = type.preferredMIMEType else {
            throw AnalysisFileError.unsupported
        }
        guard let size = resources.fileSize, size <= analysisPhotoByteLimit else {
            throw AnalysisFileError.tooLarge
        }

        let file = try FileHandle(forReadingFrom: url)
        defer { try? file.close() }
        let bytes = try file.read(upToCount: analysisPhotoByteLimit + 1) ?? Data()
        guard bytes.count <= analysisPhotoByteLimit else {
            throw AnalysisFileError.tooLarge
        }
        return PendingMediaUpload(data: bytes, fileName: url.lastPathComponent, mimeType: mime, caption: nil)
    }

    private enum AnalysisFileError: LocalizedError {
        case unsupported, tooLarge

        var errorDescription: String? {
            switch self {
            case .unsupported: "Choose a JPEG or PNG image."
            case .tooLarge: "Choose an image no larger than 20 MiB."
            }
        }
    }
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
