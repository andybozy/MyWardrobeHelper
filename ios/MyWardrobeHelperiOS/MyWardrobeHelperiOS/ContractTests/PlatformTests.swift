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

    #if os(macOS)
    func testMacPhotoSelectionRecognizesJPEGAndPNGAndRejectsOversizeFiles() throws {
        let directory = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
        defer { try? FileManager.default.removeItem(at: directory) }

        let bytes = Data([0, 1, 2])
        let png = directory.appending(path: "sample.png")
        try bytes.write(to: png)
        let upload = try ApplePlatform.analysisPhoto(at: png)
        XCTAssertEqual(upload.data, bytes)
        XCTAssertEqual(upload.fileName, "sample.png")
        XCTAssertEqual(upload.mimeType, "image/png")

        let jpeg = directory.appending(path: "sample.jpeg")
        try bytes.write(to: jpeg)
        XCTAssertEqual(try ApplePlatform.analysisPhoto(at: jpeg).mimeType, "image/jpeg")

        let unsupported = directory.appending(path: "sample.txt")
        try bytes.write(to: unsupported)
        XCTAssertThrowsError(try ApplePlatform.analysisPhoto(at: unsupported))

        let file = try FileHandle(forWritingTo: png)
        try file.truncate(atOffset: 20 * 1024 * 1024 + 1)
        try file.close()
        XCTAssertThrowsError(try ApplePlatform.analysisPhoto(at: png))
    }
    #endif
}
