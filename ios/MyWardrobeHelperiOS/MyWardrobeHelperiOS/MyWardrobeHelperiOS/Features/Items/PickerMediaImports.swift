import CoreTransferable
import Foundation
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

@MainActor
enum PickerMediaImports {
    static func itemMedia(from items: [PhotosPickerItem]) async throws -> [PendingMediaUpload] {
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

    #if os(macOS)
    static func itemMedia(fromFiles urls: [URL]) async throws -> [PendingMediaUpload] {
        try await stageBatch(urls) { url, remainingBytes in
            try await PendingMediaUpload.stageFile(
                at: url,
                purpose: .item,
                securityScoped: true,
                remainingBytes: remainingBytes
            )
        }
    }

    static func analysisPhoto(fromFile url: URL) async throws -> PendingMediaUpload {
        try await PendingMediaUpload.stageFile(at: url, purpose: .photoAnalysis, securityScoped: true)
    }
    #endif

    static func stageBatch<Input>(
        _ inputs: [Input],
        load: (Input, Int64) async throws -> PendingMediaUpload
    ) async throws -> [PendingMediaUpload] {
        let maximumFiles = MediaUploadLimits.maximumFiles
        guard (1...maximumFiles).contains(inputs.count) else {
            throw MediaUploadError.invalidFileCount(maximum: maximumFiles)
        }

        let limit = MediaUploadLimits.maximumFileBytesPerRequest
        var remainingBytes = limit
        var uploads: [PendingMediaUpload] = []
        for input in inputs {
            try Task.checkCancellation()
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
        }
        return uploads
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
