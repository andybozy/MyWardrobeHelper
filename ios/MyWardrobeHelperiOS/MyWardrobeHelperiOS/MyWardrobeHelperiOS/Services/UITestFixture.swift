#if DEBUG && targetEnvironment(simulator)
import CryptoKit
import Foundation

@MainActor
struct UITestFixture {
    let connectionViewModel: ConnectionViewModel
    let apiClient: APIClient

    static func makeIfRequested() -> Self? {
        guard ProcessInfo.processInfo.arguments.contains("--wardrobe-ui-fixture") else { return nil }

        do {
            return try make()
        } catch {
            // A broken fixture must never fall back to the real credential store.
            fatalError("Unable to initialize the item navigation UI fixture.")
        }
    }

    static var isMediaFixtureRequested: Bool {
        let arguments = ProcessInfo.processInfo.arguments
        return arguments.contains("--wardrobe-ui-fixture")
            && arguments.contains("--wardrobe-ui-media-fixture")
    }

    static func withSyntheticMedia<T>(_ consume: @MainActor ([URL]) async throws -> T) async throws -> T {
        let directory = FileManager.default.temporaryDirectory
            .appending(path: "mwh-ui-media-\(UUID().uuidString)", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(
            at: directory, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700]
        )
        defer { try? FileManager.default.removeItem(at: directory) }

        // This is the generated swatch used by the shared media contract fixtures.
        let encodedSwatch = "iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAIAAACQkWg2AAAAFklEQVR4"
            + "nGPw72ojCTGMahjVMHw1AABjh18QU951FgAAAABJRU5ErkJggg=="
        guard let png = Data(base64Encoded: encodedSwatch) else {
            throw URLError(.cannotDecodeRawData)
        }
        let photo = directory.appending(path: "wearable.png")
        let oversized = directory.appending(path: "oversized-photo.png")
        let unsupported = directory.appending(path: "unsupported.txt")
        try png.write(to: photo)
        try png.write(to: oversized)
        try Data("Unsupported fixture input".utf8).write(to: unsupported)
        do {
            let file = try FileHandle(forWritingTo: oversized)
            defer { try? file.close() }
            try file.truncate(atOffset: UInt64(MediaUploadLimits.maximumImageBytes) + 1)
        }

        if ProcessInfo.processInfo.arguments.contains("--wardrobe-ui-media-delay") {
            try await Task.sleep(for: .seconds(60))
        }
        return try await consume([photo, oversized, unsupported])
    }

    private static func make() throws -> Self {
        guard let defaults = UserDefaults(suiteName: "MyWardrobeHelper.UITest.\(UUID().uuidString)") else {
            throw URLError(.cannotCreateFile)
        }
        let profileStore = ServerProfileStore(defaults: defaults)
        let profile = ServerProfile(
            displayName: "Wardrobe UI Fixture",
            baseURLString: "https://wardrobe-ui.fixture.invalid",
            caFingerprint: String(repeating: "a", count: 64)
        )
        profileStore.save(profile)

        let storage = TrustedDeviceBundleStore(storage: UITestCredentialStorage())
        let connection = try ServerConnection(
            origin: ServerOrigin(profile.baseURLString), fingerprint: profile.caFingerprint
        )
        let key = P256.Signing.PrivateKey()
        let timestamp = "2026-01-01 00:00:00"
        let device = TrustedDeviceRecord(
            id: "ui-fixture-device", displayName: "UI test device", certificatePEM: "fixture",
            certificateFingerprintSHA256: "fixture", status: "active", pairedAt: timestamp,
            lastSeenAt: nil, revokedAt: nil, notes: nil
        )
        try storage.save(
            TrustedDeviceBundleResponse(
                device: device, certificatePEM: "fixture",
                privateKeyPEM: key.pemRepresentation, caCertificatePEM: "fixture"
            ),
            scope: connection
        )

        UITestFixtureProtocol.backend = UITestFixtureBackend(deviceID: device.id, timestamp: timestamp)
        let transport = ServerTransport(
            store: storage,
            makeSession: { _ in
                let config = URLSessionConfiguration.ephemeral
                config.protocolClasses = [UITestFixtureProtocol.self]
                return URLSession(configuration: config)
            },
            now: { Date(timeIntervalSince1970: 1_767_225_600) }
        )
        let client = APIClient(transport: transport)
        return Self(
            connectionViewModel: ConnectionViewModel(profileStore: profileStore, apiClient: client),
            apiClient: client
        )
    }
}

@MainActor
private final class UITestCredentialStorage: DeviceCredentialStorage {
    private var records: [String: Data] = [:]

    func contains(account: String) throws -> Bool { records[account] != nil }
    func read(account: String) throws -> Data? { records[account] }
    func write(_ data: Data, account: String) throws { records[account] = data }
    func remove(account: String) throws { records.removeValue(forKey: account) }
}

nonisolated private final class UITestFixtureProtocol: URLProtocol, @unchecked Sendable {
    @MainActor static var backend: UITestFixtureBackend?

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        Task { @MainActor in
            do {
                guard let backend = Self.backend, let url = request.url else {
                    throw URLError(.unsupportedURL)
                }
                let (status, data) = try backend.respond(to: request, url: url)
                guard let response = HTTPURLResponse(
                    url: url, statusCode: status, httpVersion: nil,
                    headerFields: ["Content-Type": "application/json"]
                ) else { throw URLError(.badServerResponse) }
                client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
                if !data.isEmpty { client?.urlProtocol(self, didLoad: data) }
                client?.urlProtocolDidFinishLoading(self)
            } catch {
                client?.urlProtocol(self, didFailWithError: error)
            }
        }
    }

    override func stopLoading() {}
}

@MainActor
private final class UITestFixtureBackend {
    private var items: [String: [String: JSONValue]] = [:]
    private var nextItemID = 1
    private let challenge = String(repeating: "c", count: 64)
    private let token = String(repeating: "b", count: 64)
    private let session: DeviceSessionRecord
    private let timestamp: String

    init(deviceID: String, timestamp: String) {
        self.timestamp = timestamp
        self.session = DeviceSessionRecord(
            id: "ui-fixture-session", deviceID: deviceID, status: "active",
            transportKind: "https", transportAddress: nil, startedAt: timestamp,
            lastHeartbeatAt: timestamp, expiresAt: "2026-01-01 00:01:30",
            endedAt: nil, endReason: nil
        )
        items["seed-item"] = item(id: "seed-item", name: "Fixture Linen Jacket")
    }

    func respond(to request: URLRequest, url: URL) throws -> (Int, Data) {
        guard url.scheme == "https", url.host() == "wardrobe-ui.fixture.invalid" else {
            throw URLError(.unsupportedURL)
        }
        let method = request.httpMethod ?? "GET"
        switch (method, url.path()) {
        case ("GET", "/api/v1/health"):
            return try json(200, ["status": "ok"])
        case ("POST", "/api/v1/device-sessions/challenge"):
            return try json(200, SessionChallengeResponse(challenge: challenge, expiresInSeconds: 60))
        case ("POST", "/api/v1/device-sessions/open"):
            let proof = try JSONDecoder().decode(OpenDeviceSessionRequest.self, from: body(of: request))
            guard proof.deviceID == session.deviceID, proof.challenge == challenge else {
                return try failure(401, "SESSION_PROOF_INVALID", "Unexpected fixture challenge.")
            }
            return try json(201, Lease(session: session, session_token: token))
        default:
            break
        }

        guard request.value(forHTTPHeaderField: "Authorization") == "Bearer " + token else {
            return try failure(401, "SESSION_REQUIRED", "The fixture session is required.")
        }

        switch (method, url.path()) {
        case ("GET", "/api/v1/server-info"):
            return try json(200, ["application": "MyWardrobeHelper", "version": "fixture"])
        case ("POST", "/api/v1/device-sessions/\(session.id)/heartbeat"):
            return try json(200, session)
        case ("POST", "/api/v1/device-sessions/\(session.id)/close"):
            return (204, Data())
        case ("GET", "/api/v1/items"):
            let sortedItems = items.keys.sorted().compactMap { items[$0] }
            return try json(200, ["items": sortedItems])
        case ("POST", "/api/v1/items"):
            let input = try JSONDecoder().decode(CreateItemRequest.self, from: body(of: request))
            let id = "created-item-\(nextItemID)"
            nextItemID += 1
            let created = item(id: id, name: input.name)
            items[id] = created
            return try json(201, created)
        default:
            return try respondToItem(request: request, url: url, method: method)
        }
    }

    private func respondToItem(request: URLRequest, url: URL, method: String) throws -> (Int, Data) {
        let segments = url.path().split(separator: "/")
        guard segments.count >= 4, Array(segments.prefix(3)) == ["api", "v1", "items"] else {
            throw URLError(.unsupportedURL)
        }
        let id = String(segments[3])
        guard var stored = items[id] else {
            return try failure(404, "ITEM_NOT_FOUND", "This fixture item does not exist.")
        }
        if segments.count == 5, segments[4] == "media", method == "GET" {
            if id == "seed-item" && !UITestFixture.isMediaFixtureRequested {
                return try failure(503, "MEDIA_UNAVAILABLE", "The fixture media is temporarily unavailable.")
            }
            return try json(200, ["media": [ItemMediaRecord]()])
        }
        guard segments.count == 4 else { throw URLError(.unsupportedURL) }

        switch method {
        case "GET":
            return try json(200, stored)
        case "PATCH":
            let changes = try JSONDecoder().decode([String: JSONValue].self, from: body(of: request))
            stored.merge(changes) { _, value in value }
            items[id] = stored
            return try json(200, stored)
        case "DELETE":
            items.removeValue(forKey: id)
            return (204, Data())
        default:
            throw URLError(.unsupportedURL)
        }
    }

    private func item(id: String, name: String) -> [String: JSONValue] {
        [
            "id": .string(id), "name": .string(name), "usage_contexts": .array([]),
            "recorded_use_dates": .array([]), "wear_count": .integer(0),
            "needs_repair": .boolean(false), "condition_issues": .array([]),
            "created_at": .string(timestamp), "updated_at": .string(timestamp),
        ]
    }

    private func body(of request: URLRequest) throws -> Data {
        if let body = request.httpBody { return body }
        guard let stream = request.httpBodyStream else { throw URLError(.cannotDecodeRawData) }
        stream.open()
        defer { stream.close() }

        var data = Data()
        var buffer = [UInt8](repeating: 0, count: 1024)
        while true {
            let count = stream.read(&buffer, maxLength: buffer.count)
            guard count >= 0 else { throw stream.streamError ?? URLError(.cannotDecodeRawData) }
            if count == 0 { return data }
            data.append(contentsOf: buffer.prefix(count))
        }
    }

    private func json(_ status: Int, _ value: some Encodable) throws -> (Int, Data) {
        (status, try JSONEncoder().encode(value))
    }

    private func failure(_ status: Int, _ code: String, _ message: String) throws -> (Int, Data) {
        try json(status, ["error": ["code": code, "message": message]])
    }

    private struct Lease: Encodable {
        let session: DeviceSessionRecord
        let session_token: String
    }
}
#endif
