import CoreTransferable
import Foundation
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

struct MediaFileOutcome: Identifiable, Equatable {
    enum Status: Equatable {
        case ready
        case rejected(String)
        case notUploaded
        case uploaded
        case unconfirmed

        var label: String {
            switch self {
            case .ready: "Ready to upload"
            case let .rejected(reason): reason
            case .notUploaded: "Not uploaded"
            case .uploaded: "Uploaded"
            case .unconfirmed: "Result unconfirmed"
            }
        }
    }

    let id: Int
    let name: String
    var status: Status
}

struct PreparedMediaSelection {
    let uploads: [PendingMediaUpload]
    let files: [MediaFileOutcome]

    var hasRejectedFiles: Bool { uploads.count != files.count }

    func outcomes(markingReady status: MediaFileOutcome.Status) -> [MediaFileOutcome] {
        files.map { file in
            var outcome = file
            if outcome.status == .ready { outcome.status = status }
            return outcome
        }
    }
}

@MainActor
enum PickerMediaImports {
    static func itemMedia(from items: [PhotosPickerItem]) async throws -> PreparedMediaSelection {
        try await stageBatch(items) { item, _ in
            guard let file = try await item.loadTransferable(type: PickedItemFile.self) else {
                throw SelectionError.unavailable
            }
            return file.upload
        }
    }

    static func analysisPhoto(from item: PhotosPickerItem) async throws -> PendingMediaUpload {
        guard let file = try await item.loadTransferable(type: PickedAnalysisFile.self) else {
            throw SelectionError.unavailable
        }
        try Task.checkCancellation()
        return file.upload
    }

    static func itemMedia(fromFiles urls: [URL]) async throws -> PreparedMediaSelection {
        try await stageBatch(urls, displayName: { url, _ in url.lastPathComponent }) { url, remainingBytes in
            try await PendingMediaUpload.stageFile(
                at: url,
                purpose: .item,
                securityScoped: true,
                remainingBytes: remainingBytes
            )
        }
    }

    #if os(macOS)
    static func analysisPhoto(fromFile url: URL) async throws -> PendingMediaUpload {
        try await PendingMediaUpload.stageFile(at: url, purpose: .photoAnalysis, securityScoped: true)
    }
    #endif

    static func stageBatch<Input>(
        _ inputs: [Input],
        displayName: (Input, Int) -> String = { _, index in "File \(index)" },
        load: (Input, Int64) async throws -> PendingMediaUpload
    ) async throws -> PreparedMediaSelection {
        let maximumFiles = MediaUploadLimits.maximumFiles
        guard (1...maximumFiles).contains(inputs.count) else {
            throw MediaUploadError.invalidFileCount(maximum: maximumFiles)
        }

        let limit = MediaUploadLimits.maximumFileBytesPerRequest
        var remainingBytes = limit
        var uploads: [PendingMediaUpload] = []
        var files: [MediaFileOutcome] = []
        for (offset, input) in inputs.enumerated() {
            try Task.checkCancellation()
            let index = offset + 1
            let name = displayName(input, index)
            do {
                guard remainingBytes > 0 else {
                    throw MediaUploadError.batchTooLarge(limit: limit)
                }
                let upload = try await load(input, remainingBytes)
                try Task.checkCancellation()
                guard upload.byteCount <= remainingBytes else {
                    throw MediaUploadError.batchTooLarge(limit: limit)
                }
                remainingBytes -= upload.byteCount
                uploads.append(upload)
                files.append(MediaFileOutcome(id: index, name: upload.fileName, status: .ready))
            } catch {
                if Task.isCancelled || error is CancellationError { throw CancellationError() }
                let fileName: String
                switch error {
                case let MediaUploadError.unsupportedType(name),
                     let MediaUploadError.fileTooLarge(name, _),
                     let MediaUploadError.unreadableFile(name):
                    fileName = name
                default:
                    fileName = name
                }
                let reason = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
                files.append(MediaFileOutcome(id: index, name: fileName, status: .rejected(reason)))
            }
        }
        try Task.checkCancellation()
        return PreparedMediaSelection(uploads: uploads, files: files)
    }

    private enum SelectionError: LocalizedError {
        case unavailable

        var errorDescription: String? {
            "A selected file could not be opened. Check that it is available and choose it again."
        }
    }
}

// Photos only promises the provider's file during each importing callback.
private nonisolated struct PickedItemFile: Transferable {
    let upload: PendingMediaUpload

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(importedContentType: .image) { received in
            PickedItemFile(upload: try await PendingMediaUpload.stageFile(at: received.file, purpose: .item))
        }
        FileRepresentation(importedContentType: .movie) { received in
            PickedItemFile(upload: try await PendingMediaUpload.stageFile(at: received.file, purpose: .item))
        }
    }
}

private nonisolated struct PickedAnalysisFile: Transferable {
    let upload: PendingMediaUpload

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(importedContentType: .image) { received in
            PickedAnalysisFile(upload: try await PendingMediaUpload.stageFile(at: received.file, purpose: .photoAnalysis))
        }
    }
}
