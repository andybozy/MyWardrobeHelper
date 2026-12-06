import Foundation
import XCTest

final class MediaTransportTests: XCTestCase {
    func testMediaLimitsMatchTheSharedContract() throws {
        let url = try XCTUnwrap(Bundle(for: MediaTransportTests.self).url(
            forResource: "v1", withExtension: "json", subdirectory: "contracts"
        ))
        let fixture = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
        let policy = try XCTUnwrap(fixture["media_policy"] as? [String: Any])
        for (key, value) in [
            ("max_files", Int64(MediaUploadLimits.maximumFiles)),
            ("image_bytes", MediaUploadLimits.maximumImageBytes),
            ("video_bytes", MediaUploadLimits.maximumVideoBytes),
            ("file_bytes_per_request", MediaUploadLimits.maximumFileBytesPerRequest),
            ("body_bytes", MediaUploadLimits.maximumBodyBytes),
            ("analysis_body_bytes", MediaUploadLimits.maximumAnalysisBodyBytes),
        ] {
            XCTAssertEqual((policy[key] as? NSNumber)?.int64Value, value, key)
        }
    }

    func testAppleStageRecognizesSharedFixturesByContentAndOwnsItsCopy() async throws {
        for (name, ext, type) in [
            ("swatch", "png", "image/png"), ("swatch", "jpg", "image/jpeg"),
            ("swatch", "heic", "image/heic"), ("clip", "mp4", "video/mp4"),
            ("clip", "mov", "video/quicktime"),
        ] {
            let resource = try media(name, ext)
            let path: URL
            do {
                let staged = try await PendingMediaUpload.stageFile(at: resource, purpose: .item)
                path = staged.fileURL
                XCTAssertNotEqual(path, resource)
                XCTAssertEqual(staged.mimeType, type)
                XCTAssertEqual(try Data(contentsOf: path), try Data(contentsOf: resource))
                XCTAssertEqual(try fileMode(path), 0o600)
                XCTAssertEqual(try fileMode(path.deletingLastPathComponent()), 0o700)
            }
            XCTAssertFalse(FileManager.default.fileExists(atPath: path.path))
        }
        let tiff = try media("swatch", "tiff")
        do {
            _ = try await PendingMediaUpload.stageFile(at: tiff, purpose: .item)
            XCTFail("Unlisted image content should be rejected")
        } catch MediaUploadError.unsupportedType {}
        let heic = try media("swatch", "heic")
        do {
            _ = try await PendingMediaUpload.stageFile(at: heic, purpose: .photoAnalysis)
            XCTFail("Photo analysis supports JPEG and PNG")
        } catch MediaUploadError.unsupportedType {}
    }

    func testStagingUsesDetectedFormatForMissingOrMisleadingFilename() async throws {
        let scratch = try createScratch()
        defer { try? FileManager.default.removeItem(at: scratch) }
        let png = try media("swatch", "png")
        let pathless = scratch.appending(path: "unknown")
        let misleading = scratch.appending(path: "quoted\"\ncaption.jpg")
        try FileManager.default.copyItem(at: png, to: pathless)
        try FileManager.default.copyItem(at: png, to: misleading)
        let first = try await PendingMediaUpload.stageFile(at: pathless, purpose: .photoAnalysis)
        let second = try await PendingMediaUpload.stageFile(at: misleading, purpose: .photoAnalysis)
        XCTAssertEqual(first.fileName, "unknown.png")
        XCTAssertEqual(second.fileName, "quoted__caption.jpg")
        XCTAssertEqual(first.mimeType, "image/png")
        XCTAssertEqual(second.mimeType, "image/png")
    }

    func testMultipartIsOnePrivateMeasuredFileWithARepeatedFileField() async throws {
        let png = try media("swatch", "png")
        let jpeg = try media("swatch", "jpg")
        let first = try await PendingMediaUpload.stageFile(at: png, purpose: .item)
        let second = try await PendingMediaUpload.stageFile(at: jpeg, purpose: .item)
        let path: URL
        let caption = String(repeating: "Shared caption é", count: 5_000)
        do {
            let batch = try await MultipartUpload.stage(uploads: [first, second], purpose: .item, caption: caption)
            path = batch.fileURL
            let data = try Data(contentsOf: path)
            let contents = String(decoding: data, as: UTF8.self)
            XCTAssertEqual(contents.components(separatedBy: "name=\"file\"").count, 3)
            XCTAssertEqual(contents.components(separatedBy: "name=\"caption\"").count, 2)
            XCTAssertTrue(contents.contains(caption))
            XCTAssertTrue(contents.hasSuffix("--\(batch.boundary)--\r\n"))
            XCTAssertNotNil(data.range(of: try Data(contentsOf: png)))
            XCTAssertNotNil(data.range(of: try Data(contentsOf: jpeg)))
            XCTAssertEqual(try fileMode(path), 0o600)
            let request = batch.request(path: ["api", "v1", "items", "fixture", "media"],
                                        baseURL: try XCTUnwrap(URL(string: "https://fixture.invalid")))
            XCTAssertEqual(request.httpMethod, "POST")
            XCTAssertNil(request.httpBody)
            XCTAssertEqual(request.value(forHTTPHeaderField: "Content-Length"), String(data.count))
        }
        XCTAssertFalse(FileManager.default.fileExists(atPath: path.path))
    }

    func testFileAndBatchPreflightApplyExactLimits() async throws {
        let scratch = try createScratch()
        defer { try? FileManager.default.removeItem(at: scratch) }
        let image = scratch.appending(path: "boundary")
        try FileManager.default.copyItem(at: media("swatch", "png"), to: image)
        let handle = try FileHandle(forWritingTo: image)
        defer { try? handle.close() }
        try handle.truncate(atOffset: UInt64(MediaUploadLimits.maximumImageBytes))
        let exact = try await PendingMediaUpload.stageFile(at: image, purpose: .photoAnalysis)
        XCTAssertEqual(exact.byteCount, MediaUploadLimits.maximumImageBytes)
        let frame = try await MultipartUpload.stage(uploads: [exact], purpose: .photoAnalysis)
        XCTAssertLessThanOrEqual(frame.byteCount, MediaUploadLimits.maximumAnalysisBodyBytes)
        try handle.truncate(atOffset: UInt64(MediaUploadLimits.maximumImageBytes + 1))
        do {
            _ = try await PendingMediaUpload.stageFile(at: image, purpose: .item)
            XCTFail("Image larger than its limit was admitted")
        } catch MediaUploadError.fileTooLarge(_, let limit) {
            XCTAssertEqual(limit, MediaUploadLimits.maximumImageBytes)
        }
        do {
            _ = try await PendingMediaUpload.stageFile(at: media("swatch", "png"), purpose: .item, remainingBytes: 1)
            XCTFail("The outstanding batch budget was ignored")
        } catch MediaUploadError.batchTooLarge(let limit) {
            XCTAssertEqual(limit, MediaUploadLimits.maximumFileBytesPerRequest)
        }
        do {
            _ = try await MultipartUpload.stage(
                uploads: Array(repeating: exact, count: MediaUploadLimits.maximumFiles + 1), purpose: .item
            )
            XCTFail("Too many files were accepted")
        } catch MediaUploadError.invalidFileCount(let maximum) {
            XCTAssertEqual(maximum, MediaUploadLimits.maximumFiles)
        }

        let video = scratch.appending(path: "sample.without-movie-extension")
        try FileManager.default.copyItem(at: media("clip", "mp4"), to: video)
        let videoHandle = try FileHandle(forWritingTo: video)
        defer { try? videoHandle.close() }
        let batchExceedingSize = MediaUploadLimits.maximumFileBytesPerRequest / 3 + 1
        try videoHandle.truncate(atOffset: UInt64(batchExceedingSize))
        let staged = try await PendingMediaUpload.stageFile(at: video, purpose: .item)
        do {
            _ = try await MultipartUpload.stage(uploads: [staged, staged, staged], purpose: .item)
            XCTFail("An oversized batch exceeded the total file budget")
        } catch MediaUploadError.batchTooLarge(let limit) {
            XCTAssertEqual(limit, MediaUploadLimits.maximumFileBytesPerRequest)
        }
    }

    func testCancelledStagingFinishesWithCancellation() async throws {
        let input = try media("clip", "mp4")
        let work = Task {
            withUnsafeCurrentTask { $0?.cancel() }
            return try await PendingMediaUpload.stageFile(at: input, purpose: .item)
        }
        do {
            _ = try await work.value
            XCTFail("Cancelled staging should never become an upload")
        } catch is CancellationError {}
    }

    private func media(_ name: String, _ ext: String) throws -> URL {
        try XCTUnwrap(Bundle(for: MediaTransportTests.self).url(forResource: name, withExtension: ext, subdirectory: "media"))
    }

    private func fileMode(_ url: URL) throws -> Int {
        let attributes = try FileManager.default.attributesOfItem(atPath: url.path)
        return try XCTUnwrap(attributes[.posixPermissions] as? Int)
    }

    private func createScratch() throws -> URL {
        let root = FileManager.default.temporaryDirectory.appending(path: "mwh-media-tests-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
        return root
    }
}
