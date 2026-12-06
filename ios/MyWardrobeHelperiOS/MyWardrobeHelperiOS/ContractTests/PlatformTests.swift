import Foundation
import XCTest

final class PlatformTests: XCTestCase {
    @MainActor
    func testPlatformNameAndLocalServerGuidance() {
        XCTAssertFalse(ApplePlatform.deviceName.isEmpty)
        #if os(macOS) || targetEnvironment(simulator)
        XCTAssertTrue(ApplePlatform.allowsLoopback)
        XCTAssertEqual(ApplePlatform.backendURLExample, "http://127.0.0.1:8787")
        #else
        XCTAssertFalse(ApplePlatform.allowsLoopback)
        XCTAssertTrue(ApplePlatform.backendURLExample.hasPrefix("https://"))
        #endif
    }

    func testSessionLifecycleAndTransportLabels() {
        XCTAssertTrue(ApplePlatform.canMaintainSession(in: .active))
        XCTAssertFalse(ApplePlatform.canMaintainSession(in: .inactive))
        XCTAssertFalse(ApplePlatform.canMaintainSession(in: .background))
        XCTAssertEqual(ApplePlatform.sessionTransportLabel("http"), "Local HTTP")
        XCTAssertEqual(ApplePlatform.sessionTransportLabel("https"), "HTTPS")
    }

    @MainActor
    func testPickerStagesSeriallyAndRejectsSelectionAboveCountLimitBeforeLoading() async throws {
        let photo = try mediaFixture("swatch", extension: "png")
        var remainingBudgets: [Int64] = []
        let selection = try await PickerMediaImports.stageBatch([photo, photo]) { url, remainingBytes in
            remainingBudgets.append(remainingBytes)
            return try await PendingMediaUpload.stageFile(at: url, purpose: .item)
        }
        let first = try XCTUnwrap(selection.uploads.first)
        XCTAssertEqual(selection.uploads.count, 2)
        XCTAssertFalse(selection.hasRejectedFiles)
        let limit = MediaUploadLimits.maximumFileBytesPerRequest
        XCTAssertEqual(remainingBudgets, [limit, limit - first.byteCount])

        let maximum = MediaUploadLimits.maximumFiles
        do {
            _ = try await PickerMediaImports.stageBatch(Array(repeating: photo, count: maximum + 1)) { _, _ in
                XCTFail("An over-limit group must be rejected before importing any file")
                return first
            }
            XCTFail("Expected an over-limit selection error")
        } catch MediaUploadError.invalidFileCount(let reportedMaximum) {
            XCTAssertEqual(reportedMaximum, maximum)
        }
    }

    @MainActor
    func testCancelledPickerBatchDoesNotReadAnotherFile() async throws {
        let photo = try mediaFixture("swatch", extension: "png")
        var reads = 0
        var stagedFile: URL?
        let batch = Task {
            try await PickerMediaImports.stageBatch([photo, photo]) { url, _ in
                reads += 1
                let upload = try await PendingMediaUpload.stageFile(at: url, purpose: .item)
                stagedFile = upload.fileURL
                withUnsafeCurrentTask { $0?.cancel() }
                return upload
            }
        }

        do {
            _ = try await batch.value
            XCTFail("Expected cancellation to stop the batch")
        } catch is CancellationError {
            XCTAssertEqual(reads, 1)
            let url = try XCTUnwrap(stagedFile)
            XCTAssertFalse(FileManager.default.fileExists(atPath: url.path))
            XCTAssertTrue(FileManager.default.fileExists(atPath: photo.path))
        }
    }

    @MainActor
    func testItemMediaPreflightFailureReachesTheViewModelWithoutStartingTransport() async {
        let (viewModel, target) = itemDetailModelWithoutNetwork()
        let failure = MediaUploadError.invalidFileCount(maximum: MediaUploadLimits.maximumFiles)
        await viewModel.uploadMedia(target: target, caption: nil) {
            XCTAssertEqual(viewModel.uploadProgress, .preparing)
            throw failure
        }
        XCTAssertNil(viewModel.uploadProgress)
        XCTAssertEqual(viewModel.mediaTransferMessage, failure.errorDescription)
    }

    @MainActor
    func testItemMediaCancellationClearsPreparationProgress() async {
        let (viewModel, target) = itemDetailModelWithoutNetwork()
        let selection = Task {
            await viewModel.uploadMedia(target: target, caption: "Note") {
                XCTAssertEqual(viewModel.uploadProgress, .preparing)
                withUnsafeCurrentTask { $0?.cancel() }
                throw CancellationError()
            }
        }
        await selection.value
        XCTAssertNil(viewModel.uploadProgress)
        XCTAssertEqual(viewModel.mediaTransferMessage, "Media selection cancelled.")
        XCTAssertTrue(viewModel.media.isEmpty)
    }

    @MainActor
    private func itemDetailModelWithoutNetwork() -> (ItemDetailViewModel, ItemDetailScope) {
        let transport = ServerTransport(
            store: TrustedDeviceBundleStore(storage: MemoryCredentialStorage()),
            makeSession: { _ in
                XCTFail("Preparing local media must not open a transport session")
                return URLSession(configuration: .ephemeral)
            }
        )
        let client = APIClient(transport: transport)
        let target = ItemDetailScope(
            server: ItemServerScope(baseURLString: "https://fixture.invalid", fingerprint: nil),
            itemID: "fixture"
        )
        return (ItemDetailViewModel(apiClient: client, target: target), target)
    }

    #if os(macOS)
    @MainActor
    func testMacPhotoFilePickerAdmitsJPEGAndPNGAndRejectsOversizeOrUnsupportedFiles() async throws {
        let png = try mediaFixture("swatch", extension: "png")
        let jpeg = try mediaFixture("swatch", extension: "jpg")
        let pngUpload = try await PickerMediaImports.analysisPhoto(fromFile: png)
        let jpegUpload = try await PickerMediaImports.analysisPhoto(fromFile: jpeg)
        XCTAssertEqual(pngUpload.mimeType, "image/png")
        XCTAssertEqual(jpegUpload.mimeType, "image/jpeg")
        XCTAssertGreaterThan(pngUpload.byteCount, 0)
        XCTAssertGreaterThan(jpegUpload.byteCount, 0)

        let heic = try mediaFixture("swatch", extension: "heic")
        do {
            _ = try await PickerMediaImports.analysisPhoto(fromFile: heic)
            XCTFail("Expected HEIC to be rejected for photo analysis")
        } catch MediaUploadError.unsupportedType {
            // HEIC is accepted through item media selection.
        }

        let directory = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
        defer { try? FileManager.default.removeItem(at: directory) }
        let oversized = directory.appending(path: "large.png")
        try FileManager.default.copyItem(at: png, to: oversized)
        let file = try FileHandle(forWritingTo: oversized)
        try file.truncate(atOffset: 20 * 1024 * 1024 + 1)
        try file.close()
        do {
            _ = try await PickerMediaImports.analysisPhoto(fromFile: oversized)
            XCTFail("Expected the oversized photo to be rejected")
        } catch MediaUploadError.fileTooLarge {
            // The source is intentionally sparse. No large Data allocation is needed.
        }
    }

    @MainActor
    func testMacMediaFilesRetainVerifiedImageAndVideoTypes() async throws {
        let heic = try mediaFixture("swatch", extension: "heic")
        let mp4 = try mediaFixture("clip", extension: "mp4")
        let mov = try mediaFixture("clip", extension: "mov")
        let uploads = try await PickerMediaImports.itemMedia(fromFiles: [heic, mp4, mov]).uploads
        XCTAssertEqual(uploads.map(\.mimeType), ["image/heic", "video/mp4", "video/quicktime"])
        XCTAssertTrue(uploads.allSatisfy { $0.byteCount > 0 })
    }
    #endif

    private func mediaFixture(_ name: String, extension fileExtension: String) throws -> URL {
        try XCTUnwrap(Bundle(for: Self.self).url(
            forResource: name,
            withExtension: fileExtension,
            subdirectory: "media"
        ))
    }
}
