import Foundation
import XCTest

@MainActor
private final class FixtureMediaUpload: ItemMediaUploading {
    typealias Reporter = @MainActor @Sendable (MediaUploadProgress) -> Void
    var respond: (@MainActor (@escaping Reporter) async throws -> [ItemMediaRecord])?
    private(set) var submissions: [[String]] = []
    private(set) var captions: [String?] = []

    func uploadItemMedia(
        itemID: String, uploads: [PendingMediaUpload], baseURL: URL, caption: String?,
        progressHandler: @escaping Reporter
    ) async throws -> [ItemMediaRecord] {
        submissions.append(uploads.map(\.fileName))
        captions.append(caption)
        guard let respond else { throw URLError(.unsupportedURL) }
        return try await respond(progressHandler)
    }
}

final class ItemMediaOutcomeTests: XCTestCase {
    @MainActor
    private var target: ItemDetailScope {
        ItemDetailScope(
            server: ItemServerScope(baseURLString: "https://fixture.invalid", fingerprint: nil),
            itemID: "fixture"
        )
    }

    @MainActor
    func testMixedPickerFailuresIdentifyEachFileAndSendNothing() async throws {
        let photo = try fixture("swatch", "png")
        let unsupported = try fixture("swatch", "tiff")
        let scratch = try scratchDirectory()
        defer { try? FileManager.default.removeItem(at: scratch) }
        let missing = scratch.appending(path: "missing-photo.png")
        let largePhoto = scratch.appending(path: "oversized-photo.png")
        try FileManager.default.copyItem(at: photo, to: largePhoto)
        let handle = try FileHandle(forWritingTo: largePhoto)
        defer { try? handle.close() }
        try handle.truncate(atOffset: UInt64(MediaUploadLimits.maximumImageBytes) + 1)

        let uploader = FixtureMediaUpload()
        let vm = ItemDetailViewModel(apiClient: APIClient(), mediaUploadClient: uploader, target: target)
        var stagedPaths: [URL] = []
        await vm.uploadMedia(target: target, caption: "Shared") {
            let prepared = try await PickerMediaImports.itemMedia(fromFiles: [photo, missing, largePhoto, unsupported])
            stagedPaths = prepared.uploads.map(\.fileURL)
            return prepared
        }
        XCTAssertEqual(vm.mediaFileOutcomes.map(\.name), ["swatch.png", "missing-photo.png", "oversized-photo.png", "swatch.tiff"])
        XCTAssertEqual(vm.mediaFileOutcomes.map(\.status), [
            .notUploaded,
            .rejected("The app could not read missing-photo.png."),
            .rejected("oversized-photo.png exceeds the 20 MiB file limit."),
            .rejected("The format of swatch.tiff is unsupported for this upload."),
        ])
        XCTAssertEqual(vm.mediaFileOutcomes.map(\.id), [1, 2, 3, 4])
        XCTAssertEqual(vm.mediaTransferMessage, "Upload skipped. Choose valid files and try again.")
        XCTAssertTrue(uploader.submissions.isEmpty)
        XCTAssertEqual(stagedPaths.count, 1)
        XCTAssertFalse(stagedPaths.contains { FileManager.default.fileExists(atPath: $0.path) })
        XCTAssertNil(vm.uploadProgress)
    }

    @MainActor
    func testAFullBatchBudgetStopsReadingFurtherFiles() async throws {
        let video = try fixture("clip", "mp4")
        let scratch = try scratchDirectory()
        defer { try? FileManager.default.removeItem(at: scratch) }
        let candidate = scratch.appending(path: "limit.mp4")
        try FileManager.default.copyItem(at: video, to: candidate)
        let handle = try FileHandle(forWritingTo: candidate)
        defer { try? handle.close() }
        try handle.truncate(atOffset: UInt64(MediaUploadLimits.maximumVideoBytes))
        let staged = try await PendingMediaUpload.stageFile(at: candidate, purpose: .item)

        var budgets: [Int64] = []
        let prepared = try await PickerMediaImports.stageBatch([1, 2, 3]) { _, remaining in
            budgets.append(remaining)
            return staged
        }
        XCTAssertEqual(budgets, [MediaUploadLimits.maximumFileBytesPerRequest, MediaUploadLimits.maximumVideoBytes])
        XCTAssertTrue(prepared.hasRejectedFiles)
        XCTAssertEqual(prepared.outcomes(markingReady: .notUploaded).map(\.status), [
            .notUploaded, .notUploaded, .rejected("The selected files exceed 256 MiB in total."),
        ])
    }

    @MainActor
    func testWholeBatchRejectedOrCommittedUsingOneUploadEach() async throws {
        let photos = [try fixture("swatch", "png"), try fixture("swatch", "jpg")]
        let uploader = FixtureMediaUpload()
        let vm = ItemDetailViewModel(apiClient: APIClient(), mediaUploadClient: uploader, target: target)
        let existing = try record(id: "existing", fileName: "existing.png")
        vm.media = [existing]
        uploader.respond = { reporter in
            reporter(.sending(sent: 42, total: 102))
            throw APIClientError.server(status: 415, body: ServerErrorBody(
                code: "UNSUPPORTED_MEDIA_TYPE", message: "The server rejected the selected format.",
                details: nil, requestID: nil
            ))
        }

        await vm.uploadMedia(target: target, caption: "Batch caption") {
            try await PickerMediaImports.itemMedia(fromFiles: photos)
        }
        XCTAssertEqual(uploader.submissions, [["swatch.png", "swatch.jpg"]])
        XCTAssertEqual(vm.media, [existing])
        XCTAssertEqual(vm.mediaFileOutcomes.map(\.status), [.notUploaded, .notUploaded])
        XCTAssertEqual(vm.mediaTransferMessage, "The server rejected the selected format.")

        let first = try record(id: "one", fileName: "swatch.png")
        let second = try record(id: "two", fileName: "swatch.jpg")
        uploader.respond = { reporter in
            reporter(.sending(sent: 102, total: 102))
            reporter(.processing)
            return [first, second]
        }
        await vm.uploadMedia(target: target, caption: "Batch caption") {
            try await PickerMediaImports.itemMedia(fromFiles: photos)
        }
        XCTAssertEqual(uploader.submissions, [["swatch.png", "swatch.jpg"], ["swatch.png", "swatch.jpg"]])
        XCTAssertEqual(uploader.captions, ["Batch caption", "Batch caption"])
        XCTAssertEqual(vm.media, [existing, first, second])
        XCTAssertEqual(vm.mediaFileOutcomes.map(\.status), [.uploaded, .uploaded])
        XCTAssertEqual(vm.mediaTransferMessage, "Uploaded 2 media files.")
        XCTAssertNil(vm.uploadProgress)
    }

    @MainActor
    func testIncompleteConfirmationDoesNotPretendOneFileWasUploaded() async throws {
        let photos = [try fixture("swatch", "png"), try fixture("swatch", "jpg")]
        let uploader = FixtureMediaUpload()
        let vm = ItemDetailViewModel(apiClient: APIClient(), mediaUploadClient: uploader, target: target)
        let first = try record(id: "one", fileName: "swatch.png")
        uploader.respond = { reporter in
            reporter(.sending(sent: 100, total: 100))
            reporter(.processing)
            return [first]
        }
        await vm.uploadMedia(target: target, caption: nil) {
            try await PickerMediaImports.itemMedia(fromFiles: photos)
        }
        XCTAssertEqual(uploader.submissions.count, 1)
        XCTAssertTrue(vm.media.isEmpty)
        XCTAssertEqual(vm.mediaFileOutcomes.map(\.status), [.unconfirmed, .unconfirmed])
        XCTAssertTrue(vm.mediaTransferMessage?.contains("Reload media to check the server result.") == true)
    }

    @MainActor
    func testCancellationAfterHandoffIsUnconfirmedAndLateProgressCannotAffectNextUpload() async throws {
        let photo = try fixture("swatch", "png")
        let uploader = FixtureMediaUpload()
        let vm = ItemDetailViewModel(apiClient: APIClient(), mediaUploadClient: uploader, target: target)
        let first = HeldItemRead<[ItemMediaRecord]>()
        var obsoleteReporter: FixtureMediaUpload.Reporter?
        uploader.respond = { reporter in
            obsoleteReporter = reporter
            reporter(.sending(sent: 25, total: 100))
            return try await first.read()
        }
        let transfer = Task {
            await vm.uploadMedia(target: target, caption: nil) {
                try await PickerMediaImports.itemMedia(fromFiles: [photo])
            }
        }
        await fulfillment(of: [first.started], timeout: 2)
        XCTAssertEqual(vm.uploadProgress, .sending(sent: 25, total: 100))
        vm.noteMediaCancellation()
        transfer.cancel()
        obsoleteReporter?(.processing)
        XCTAssertTrue(vm.isCancellingUpload)
        XCTAssertEqual(vm.uploadProgress, .sending(sent: 25, total: 100))
        first.resolve(.failure(URLError(.cancelled)))
        await transfer.value
        XCTAssertNil(vm.uploadProgress)
        XCTAssertFalse(vm.isCancellingUpload)
        XCTAssertEqual(vm.mediaFileOutcomes.map(\.status), [.unconfirmed])
        XCTAssertEqual(vm.mediaTransferMessage, "Upload cancelled. Reload media to check the server result.")
        XCTAssertTrue(vm.media.isEmpty)

        let second = HeldItemRead<[ItemMediaRecord]>()
        let confirmed = try record(id: "new", fileName: "swatch.png")
        uploader.respond = { reporter in
            reporter(.sending(sent: 50, total: 100))
            return try await second.read()
        }
        let next = Task {
            await vm.uploadMedia(target: target, caption: nil) {
                try await PickerMediaImports.itemMedia(fromFiles: [photo])
            }
        }
        await fulfillment(of: [second.started], timeout: 2)
        obsoleteReporter?(.processing)
        XCTAssertEqual(vm.uploadProgress, .sending(sent: 50, total: 100))
        second.resolve(.success([confirmed]))
        await next.value
        XCTAssertNil(vm.uploadProgress)
        XCTAssertEqual(vm.media, [confirmed])
        XCTAssertEqual(vm.mediaFileOutcomes.map(\.status), [.uploaded])
        XCTAssertEqual(uploader.submissions.count, 2)
    }

    private func fixture(_ name: String, _ ext: String) throws -> URL {
        try XCTUnwrap(Bundle(for: ItemMediaOutcomeTests.self).url(forResource: name, withExtension: ext, subdirectory: "media"))
    }

    private func scratchDirectory() throws -> URL {
        let scratch = FileManager.default.temporaryDirectory.appending(path: "mwh-media-outcomes-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: false)
        return scratch
    }

    @MainActor
    private func record(id: String, fileName: String) throws -> ItemMediaRecord {
        let item: [String: Any] = [
            "id": id, "item_id": target.itemID, "media_kind": "image", "relative_file_path": "media/fixture.png",
            "original_filename": fileName, "mime_type": "image/png", "file_size_bytes": 100,
            "sort_order": 0, "created_at": "2024-01-03 00:00:00",
        ]
        return try JSONDecoder().decode(ItemMediaRecord.self, from: JSONSerialization.data(withJSONObject: item))
    }
}
