import Foundation

nonisolated enum MediaUploadLimits {
    static let maximumFiles = 8
    static let maximumImageBytes: Int64 = 20 * 1024 * 1024
    static let maximumVideoBytes: Int64 = 128 * 1024 * 1024
    static let maximumFileBytesPerRequest: Int64 = 256 * 1024 * 1024
    static let maximumBodyBytes: Int64 = 257 * 1024 * 1024
    static let maximumAnalysisBodyBytes: Int64 = 21 * 1024 * 1024
    static let copyChunkBytes = 64 * 1024
    static let prefixBytes = 16 * 1024
}

nonisolated enum MediaUploadPurpose: Sendable {
    case item
    case photoAnalysis
}

nonisolated enum MediaUploadError: LocalizedError {
    case invalidFileCount(maximum: Int)
    case unsupportedType(fileName: String)
    case fileTooLarge(fileName: String, limit: Int64)
    case batchTooLarge(limit: Int64)
    case unreadableFile(fileName: String)
    case envelopeTooLarge(limit: Int64)
    case cannotPrepareUpload

    var errorDescription: String? {
        switch self {
        case let .invalidFileCount(maximum):
            return maximum == 1 ? "Select one photo." : "Select between 1 and \(maximum) files."
        case let .unsupportedType(fileName):
            return "The format of \(fileName) is unsupported for this upload."
        case let .fileTooLarge(fileName, limit):
            return "\(fileName) exceeds the \(limit / (1024 * 1024)) MiB file limit."
        case let .batchTooLarge(limit):
            return "The selected files exceed \(limit / (1024 * 1024)) MiB in total."
        case let .unreadableFile(fileName):
            return "The app could not read \(fileName)."
        case let .envelopeTooLarge(limit):
            return "The request exceeds \(limit / (1024 * 1024)) MiB including upload headers."
        case .cannotPrepareUpload:
            return "The app could not prepare temporary storage for this upload."
        }
    }
}

nonisolated enum MediaUploadProgress: Equatable, Sendable {
    case preparing
    case sending(sent: Int64, total: Int64)
    case processing
}

nonisolated struct PendingMediaUpload: Equatable, Sendable {
    private let file: UploadScratchFile
    private let format: UploadMediaFormat
    let fileName: String
    let byteCount: Int64

    var mimeType: String { format.mimeType }
    var fileURL: URL { file.url }

    static func == (left: Self, right: Self) -> Bool { left.fileURL == right.fileURL }

    @concurrent
    static func stageFile(
        at url: URL, purpose: MediaUploadPurpose, securityScoped: Bool = false, remainingBytes: Int64? = nil
    ) async throws -> Self {
        try Task.checkCancellation()
        let accessing = securityScoped && url.startAccessingSecurityScopedResource()
        defer { if accessing { url.stopAccessingSecurityScopedResource() } }

        let name = safeFileName(url.lastPathComponent)
        guard url.isFileURL,
              let values = try? url.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey]),
              values.isRegularFile == true, let size = values.fileSize else {
            throw MediaUploadError.unreadableFile(fileName: name)
        }
        let maxCandidateSize = purpose == .photoAnalysis ? MediaUploadLimits.maximumImageBytes : MediaUploadLimits.maximumVideoBytes
        guard size <= maxCandidateSize else {
            throw MediaUploadError.fileTooLarge(fileName: name, limit: maxCandidateSize)
        }

        guard let input = try? FileHandle(forReadingFrom: url) else {
            throw MediaUploadError.unreadableFile(fileName: name)
        }
        defer { try? input.close() }
        guard let prefix = try? input.read(upToCount: MediaUploadLimits.prefixBytes),
              let format = UploadMediaFormat.detect(prefix),
              purpose == .item || format.canAnalyzePhoto else {
            throw MediaUploadError.unsupportedType(fileName: name)
        }

        func checkSize(_ length: Int64) throws {
            guard length <= format.maximumBytes else {
                throw MediaUploadError.fileTooLarge(fileName: name, limit: format.maximumBytes)
            }
            if let remainingBytes, length > remainingBytes {
                throw MediaUploadError.batchTooLarge(limit: MediaUploadLimits.maximumFileBytesPerRequest)
            }
        }

        try checkSize(Int64(size))
        let file = try UploadScratchFile()
        let output = try FileHandle(forWritingTo: file.url)
        defer { try? output.close() }
        var written = Int64(prefix.count)
        try checkSize(written)
        try output.write(contentsOf: prefix)

        while true {
            try Task.checkCancellation()
            guard let next = try input.read(upToCount: MediaUploadLimits.copyChunkBytes), !next.isEmpty else { break }
            written += Int64(next.count)
            try checkSize(written)
            try output.write(contentsOf: next)
        }
        try Task.checkCancellation()
        let displayName = (name as NSString).pathExtension.isEmpty ? "\(name).\(format.fileExtension)" : name
        return Self(file: file, format: format, fileName: displayName, byteCount: written)
    }

    private static func safeFileName(_ name: String) -> String {
        let forbidden = CharacterSet.controlCharacters.union(CharacterSet(charactersIn: "\"\\/"))
        let cleaned = String(String.UnicodeScalarView(name.unicodeScalars.prefix(150).map {
            forbidden.contains($0) ? "_" : $0
        })).trimmingCharacters(in: .whitespacesAndNewlines)
        return ["", ".", ".."].contains(cleaned) ? "Media" : cleaned
    }

    func isAllowed(for purpose: MediaUploadPurpose) -> Bool {
        purpose == .item || format.canAnalyzePhoto
    }
}

nonisolated private enum UploadMediaFormat {
    case jpeg
    case png
    case heic
    case heif
    case mp4
    case quickTime
    case classicQuickTime

    var mimeType: String {
        switch self {
        case .jpeg: "image/jpeg"
        case .png: "image/png"
        case .heic: "image/heic"
        case .heif: "image/heif"
        case .mp4: "video/mp4"
        case .quickTime: "video/quicktime"
        case .classicQuickTime: "application/octet-stream"
        }
    }

    var fileExtension: String {
        switch self {
        case .jpeg: "jpg"
        case .png: "png"
        case .heic: "heic"
        case .heif: "heif"
        case .mp4: "mp4"
        case .quickTime, .classicQuickTime: "mov"
        }
    }

    var maximumBytes: Int64 {
        switch self {
        case .jpeg, .png, .heic, .heif: MediaUploadLimits.maximumImageBytes
        case .mp4, .quickTime, .classicQuickTime: MediaUploadLimits.maximumVideoBytes
        }
    }

    var canAnalyzePhoto: Bool { self == .jpeg || self == .png }

    static func detect(_ data: Data) -> Self? {
        let bytes = Array(data)
        if bytes.starts(with: [0xff, 0xd8, 0xff]),
           let index = bytes.dropFirst(3).firstIndex(where: { $0 != 0xff }),
           bytes.count >= index + 3, ((0xc0...0xcf).contains(bytes[index]) || (0xdb...0xfe).contains(bytes[index])),
           bigEndian(bytes[(index + 1)..<(index + 3)]) >= 2 {
            return .jpeg
        }
        if bytes.count >= 33, bytes.starts(with: [137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82]),
           (1...0x7fff_ffff).contains(bigEndian(bytes[16..<20])),
           (1...0x7fff_ffff).contains(bigEndian(bytes[20..<24])) {
            return .png
        }
        return containerFormat(bytes)
    }

    private static func containerFormat(_ bytes: [UInt8]) -> Self? {
        guard bytes.count >= 8 else { return nil }
        let name = String(decoding: bytes[4..<8], as: UTF8.self)
        let shortLength = bigEndian(bytes[0..<4])
        let headerSize = shortLength == 1 ? 16 : 8
        guard bytes.count >= headerSize else { return nil }
        let length = shortLength == 1 ? bigEndian(bytes[8..<16]) : shortLength
        if name != "ftyp" {
            // The backend verifies classic movie track and data atoms. Avoid declaring a MIME type for a box prefix alone.
            if name == "wide", length == 8 { return .classicQuickTime }
            if ["moov", "mdat"].contains(name), shortLength == 0 || length >= headerSize { return .classicQuickTime }
            return nil
        }

        guard length <= bytes.count, length >= headerSize + 8,
              (length - UInt64(headerSize) - 8).isMultiple(of: 4) else { return nil }
        let major = String(decoding: bytes[headerSize..<(headerSize + 4)], as: UTF8.self)
        let excluded = ["avif", "avis", "msf1", "hevc", "hevx", "M4A ", "M4B ", "M4P ", "F4A ", "F4B "]
        guard !excluded.contains(major) else { return nil }
        let brands = [major] + stride(from: headerSize + 8, to: Int(length), by: 4).map {
            String(decoding: bytes[$0..<($0 + 4)], as: UTF8.self)
        }
        if brands.contains(where: { ["heic", "heix", "heim", "heis"].contains($0) }) { return .heic }
        if brands.contains("mif1") { return .heif }
        if brands.contains("qt  ") { return .quickTime }
        if brands.contains(where: {
            $0.hasPrefix("mp4") || ["isom", "iso2", "iso3", "iso4", "iso5", "iso6", "iso7", "iso8", "iso9", "avc1", "dash", "M4V ", "MSNV"].contains($0)
        }) { return .mp4 }
        return nil
    }

    private static func bigEndian(_ bytes: ArraySlice<UInt8>) -> UInt64 {
        bytes.reduce(0) { ($0 << 8) | UInt64($1) }
    }
}

nonisolated private final class UploadScratchFile: Sendable {
    private let directory: URL
    let url: URL

    init() throws {
        let manager = FileManager.default
        let scratch = manager.temporaryDirectory.appending(path: "mwh-upload-\(UUID().uuidString)", directoryHint: .isDirectory)
        try manager.createDirectory(at: scratch, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
        let location = scratch.appending(path: "content", directoryHint: .notDirectory)
        guard manager.createFile(atPath: location.path, contents: nil, attributes: [.posixPermissions: 0o600]) else {
            try? manager.removeItem(at: scratch)
            throw MediaUploadError.cannotPrepareUpload
        }
        self.directory = scratch
        self.url = location
    }

    deinit { try? FileManager.default.removeItem(at: directory) }
}

nonisolated struct MultipartUpload: Sendable {
    private let file: UploadScratchFile
    let boundary: String
    let byteCount: Int64
    var fileURL: URL { file.url }

    @concurrent
    static func stage(uploads: [PendingMediaUpload], purpose: MediaUploadPurpose, caption: String? = nil) async throws -> Self {
        try Task.checkCancellation()
        let maxFiles = purpose == .item ? MediaUploadLimits.maximumFiles : 1
        guard (1...maxFiles).contains(uploads.count) else { throw MediaUploadError.invalidFileCount(maximum: maxFiles) }
        let totalFileBytes = uploads.reduce(Int64(0)) { $0 + $1.byteCount }
        guard totalFileBytes <= MediaUploadLimits.maximumFileBytesPerRequest else {
            throw MediaUploadError.batchTooLarge(limit: MediaUploadLimits.maximumFileBytesPerRequest)
        }
        if let unsupported = uploads.first(where: { !$0.isAllowed(for: purpose) }) {
            throw MediaUploadError.unsupportedType(fileName: unsupported.fileName)
        }

        let maxBody = purpose == .item ? MediaUploadLimits.maximumBodyBytes : MediaUploadLimits.maximumAnalysisBodyBytes
        let boundary = "MyWardrobeHelperBoundary-\(UUID().uuidString)"
        let fileHeaders = uploads.map {
            "--\(boundary)\r\nContent-Disposition: form-data; name=\"file\"; filename=\"\($0.fileName)\"\r\nContent-Type: \($0.mimeType)\r\n\r\n"
        }
        let closing = "--\(boundary)--\r\n"
        let sharedCaption = purpose == .item && caption?.isEmpty == false ? caption : nil
        let captionHeader = "--\(boundary)\r\nContent-Disposition: form-data; name=\"caption\"\r\n\r\n"
        let regularFraming = Int64(closing.utf8.count + fileHeaders.reduce(0) { $0 + $1.utf8.count + 2 })
        let captionFraming = sharedCaption == nil ? 0 : Int64(captionHeader.utf8.count + 2)
        let remainingForCaption = maxBody - totalFileBytes - regularFraming - captionFraming
        guard remainingForCaption >= 0, Int64(sharedCaption?.utf8.count ?? 0) <= remainingForCaption else {
            throw MediaUploadError.envelopeTooLarge(limit: maxBody)
        }

        let file = try UploadScratchFile()
        let output = try FileHandle(forWritingTo: file.url)
        defer { try? output.close() }
        var written: Int64 = 0

        func write(_ bytes: Data) throws {
            try Task.checkCancellation()
            written += Int64(bytes.count)
            guard written <= maxBody else { throw MediaUploadError.envelopeTooLarge(limit: maxBody) }
            try output.write(contentsOf: bytes)
        }

        func writeText(_ text: String) throws {
            let utf8 = text.utf8
            var start = utf8.startIndex
            while start < utf8.endIndex {
                let end = utf8.index(start, offsetBy: MediaUploadLimits.copyChunkBytes, limitedBy: utf8.endIndex) ?? utf8.endIndex
                try write(Data(utf8[start..<end]))
                start = end
            }
        }

        if let sharedCaption {
            try writeText(captionHeader)
            try writeText(sharedCaption)
            try writeText("\r\n")
        }
        for (upload, header) in zip(uploads, fileHeaders) {
            try writeText(header)
            let input = try FileHandle(forReadingFrom: upload.fileURL)
            defer { try? input.close() }
            var observed: Int64 = 0
            while let next = try input.read(upToCount: MediaUploadLimits.copyChunkBytes), !next.isEmpty {
                observed += Int64(next.count)
                guard observed <= upload.byteCount else { throw MediaUploadError.unreadableFile(fileName: upload.fileName) }
                try write(next)
            }
            guard observed == upload.byteCount else { throw MediaUploadError.unreadableFile(fileName: upload.fileName) }
            try writeText("\r\n")
        }
        try writeText(closing)
        return Self(file: file, boundary: boundary, byteCount: written)
    }

    func request(path: [String], baseURL: URL) -> URLRequest {
        var url = baseURL
        path.forEach { url.append(component: $0) }
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 60)
        request.httpMethod = "POST"
        request.setValue("multipart/form-data; boundary=\(boundary)", forHTTPHeaderField: "Content-Type")
        request.setValue(String(byteCount), forHTTPHeaderField: "Content-Length")
        return request
    }
}

@MainActor
struct MediaUploadClient {
    private let client: APIClient

    init(client: APIClient) {
        self.client = client
    }

    init() {
        self.init(client: APIClient())
    }

    func uploadItemMedia(
        itemID: String,
        uploads: [PendingMediaUpload],
        baseURL: URL,
        caption: String? = nil,
        progressHandler: @escaping @MainActor @Sendable (MediaUploadProgress) -> Void
    ) async throws -> [ItemMediaRecord] {
        progressHandler(.preparing)
        let body = try await MultipartUpload.stage(uploads: uploads, purpose: .item, caption: caption)
        let request = body.request(path: ["api", "v1", "items", itemID, "media"], baseURL: baseURL)
        let data = try await client.performAuthorizedUpload(request, body: body, baseURL: baseURL, progress: progressHandler)
        do {
            return try JSONDecoder().decode(ItemMediaListResponse.self, from: data).media
        } catch {
            throw APIClientError.decoding(error)
        }
    }
}
