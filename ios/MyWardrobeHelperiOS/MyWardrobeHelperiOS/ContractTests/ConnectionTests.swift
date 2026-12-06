import CryptoKit
import Foundation
import Security
import XCTest

@MainActor
final class MemoryCredentialStorage: DeviceCredentialStorage {
    var records: [String: Data] = [:]
    var suppressWrites = false
    private(set) var reads: [String] = []

    func contains(account: String) throws -> Bool { records[account] != nil }
    func read(account: String) throws -> Data? {
        reads.append(account)
        return records[account]
    }
    func write(_ data: Data, account: String) throws {
        if !suppressWrites { records[account] = data }
    }
    func remove(account: String) throws { records.removeValue(forKey: account) }
}

nonisolated private final class ConnectionProtocol: URLProtocol, @unchecked Sendable {
    typealias Handler = @MainActor (URLRequest) throws -> (Int, Data)
    @MainActor static var handler: Handler?

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        Task { @MainActor in
            do {
                let handler = try XCTUnwrap(Self.handler)
                let (status, data) = try handler(request)
                let response = try XCTUnwrap(HTTPURLResponse(
                    url: XCTUnwrap(request.url), statusCode: status,
                    httpVersion: nil, headerFields: ["Content-Type": "application/json"]
                ))
                client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
                client?.urlProtocol(self, didLoad: data)
                client?.urlProtocolDidFinishLoading(self)
            } catch {
                client?.urlProtocol(self, didFailWithError: error)
            }
        }
    }

    override func stopLoading() {}
}

final class ConnectionTests: XCTestCase {
    @MainActor private let authorityPin = String(repeating: "a", count: 64)
    @MainActor private let now = Date(timeIntervalSince1970: 1_767_225_600)
    @MainActor private let challenge = String(repeating: "c", count: 64)
    @MainActor private let legacyAccount = "default-paired-device"

    func testURLPoliciesAndCanonicalScope() throws {
        let local = try ServerOrigin(" HTTPS://Wardrobe.Fixture.Invalid.:443/ ", allowsLoopback: true)
        XCTAssertEqual(local.url.absoluteString, "https://wardrobe.fixture.invalid")
        XCTAssertEqual(local.port, 443)
        XCTAssertEqual(try ServerOrigin("http://[0:0:0:0:0:0:0:1]:80/", allowsLoopback: true).url.absoluteString, "http://[::1]")
        XCTAssertTrue(try ServerOrigin("http://127.0.0.2", allowsLoopback: true).isLoopback)
        for value in [
            "wardrobe.fixture.invalid", "file:///tmp/wardrobe", "ftp://wardrobe.fixture.invalid",
            "https://user@wardrobe.fixture.invalid", "https://user:pass@wardrobe.fixture.invalid",
            "https://wardrobe.fixture.invalid/api", "https://wardrobe.fixture.invalid/%2f",
            "https://wardrobe.fixture.invalid/?query=yes", "https://wardrobe.fixture.invalid/#fragment",
            "https://wardrobe.fixture.invalid:0", "https://wardrobe.fixture.invalid:65536",
            "https://wardrobe.fixture.invalid\\extra", "https://wardrobe.\nfixture.invalid",
            "https://127.1", "https://2130706433", "http://0.0.0.0", "http://[::]",
            "http://wardrobe.fixture.invalid", "http://192.0.2.1",
        ] {
            XCTAssertThrowsError(try ServerOrigin(value, allowsLoopback: true), value)
        }
        for physicalLoopback in ["http://localhost", "https://127.0.0.1", "https://[::1]", "https://[::ffff:127.0.0.1]"] {
            XCTAssertThrowsError(try ServerOrigin(physicalLoopback, allowsLoopback: false), physicalLoopback)
        }
        XCTAssertEqual(try ServerOrigin("https://192.0.2.1:8787", allowsLoopback: false).port, 8787)
        XCTAssertThrowsError(try ServerConnection(origin: local, fingerprint: nil))
        XCTAssertThrowsError(try ServerConnection(origin: local, fingerprint: "certificate"))
        let fingerprint = Array(repeating: "AB", count: 32).joined(separator: ":")
        XCTAssertEqual(try ServerConnection(origin: local, fingerprint: fingerprint).pin, String(repeating: "ab", count: 32))
    }

    @MainActor
    func testScopedCredentialReadbackPreservesUnboundLegacyOnFailure() throws {
        let storage = MemoryCredentialStorage()
        storage.records[legacyAccount] = Data("synthetic legacy data".utf8)
        let store = TrustedDeviceBundleStore(storage: storage)
        let origin = try ServerOrigin("https://wardrobe.fixture.invalid")
        let scope = try ServerConnection(origin: origin, fingerprint: authorityPin)
        let equivalent = try ServerConnection(origin: ServerOrigin("HTTPS://Wardrobe.Fixture.Invalid:443/"), fingerprint: authorityPin)
        let differentPort = try ServerConnection(origin: ServerOrigin("https://wardrobe.fixture.invalid:8788"), fingerprint: authorityPin)
        let differentPin = try ServerConnection(origin: origin, fingerprint: String(repeating: "b", count: 64))
        let bundle = try self.bundle(key: P256.Signing.PrivateKey())
        XCTAssertTrue(try store.hasLegacyCredential())
        XCTAssertNil(try store.load(scope: scope))
        storage.suppressWrites = true
        XCTAssertThrowsError(try store.save(bundle, scope: scope))
        XCTAssertTrue(try store.hasLegacyCredential())
        XCTAssertFalse(storage.reads.contains(legacyAccount))
        storage.suppressWrites = false
        try store.save(bundle, scope: scope)
        XCTAssertEqual(try store.load(scope: equivalent), bundle)
        XCTAssertNil(try store.load(scope: differentPort))
        XCTAssertNil(try store.load(scope: differentPin))
        XCTAssertFalse(try store.hasLegacyCredential())
        try store.save(bundle, scope: differentPort)
        try store.clear(scope: scope)
        XCTAssertNil(try store.load(scope: scope))
        XCTAssertEqual(try store.load(scope: differentPort), bundle)
    }

    func testPinnedCARequiresTheExpectedHostAndValidDates() throws {
        let url = try XCTUnwrap(Bundle(for: ConnectionTests.self).url(
            forResource: "tls_test_chain", withExtension: "json", subdirectory: "contracts"
        ))
        let chain = try JSONDecoder().decode([String: Data].self, from: Data(contentsOf: url))
        let authority = try XCTUnwrap(chain["authority"])
        let leaf = try XCTUnwrap(chain["server"])
        let sa = try XCTUnwrap(SecCertificateCreateWithData(nil, authority as CFData))
        let sl = try XCTUnwrap(SecCertificateCreateWithData(nil, leaf as CFData))
        let pin = ServerConnection.fingerprint(of: authority)
        let validDate = try XCTUnwrap(ISO8601DateFormatter().date(from: "2027-01-03T00:00:00Z"))
        let expiredDate = try XCTUnwrap(ISO8601DateFormatter().date(from: "2040-01-03T00:00:00Z"))
        func validated(host: String, pin: String, date: Date) throws -> Bool {
            let origin = try ServerOrigin("https://\(host)")
            let connection = try ServerConnection(origin: origin, fingerprint: pin)
            var trust: SecTrust?
            XCTAssertEqual(SecTrustCreateWithCertificates([sl, sa] as CFArray, SecPolicyCreateBasicX509(), &trust), errSecSuccess)
            let candidate = try XCTUnwrap(trust)
            XCTAssertEqual(SecTrustSetVerifyDate(candidate, date as CFDate), errSecSuccess)
            return ServerTrustDelegate(connection: connection).validate(candidate)
        }
        XCTAssertTrue(try validated(host: "wardrobe.fixture.invalid", pin: pin, date: validDate))
        XCTAssertFalse(try validated(host: "other.fixture.invalid", pin: pin, date: validDate))
        XCTAssertFalse(try validated(host: "wardrobe.fixture.invalid", pin: String(repeating: "0", count: 64), date: validDate))
        XCTAssertFalse(try validated(host: "wardrobe.fixture.invalid", pin: pin, date: expiredDate))
    }

    @MainActor
    func testProofAndHeartbeatThenRecoverReadOnlyOnce() async throws {
        let key = P256.Signing.PrivateKey()
        let (client, baseURL) = try await setup(key: key)
        var openings = 0
        var itemReads = 0
        ConnectionProtocol.handler = { request in
            switch request.url?.path {
            case "/api/v1/device-sessions/challenge":
                XCTAssertNil(request.value(forHTTPHeaderField: "Authorization"))
                return try self.json(200, ["challenge": self.challenge, "expires_in_seconds": 60])
            case "/api/v1/device-sessions/open":
                XCTAssertNil(request.value(forHTTPHeaderField: "Authorization"))
                let body = try JSONDecoder().decode(OpenDeviceSessionRequest.self, from: self.requestBody(request))
                XCTAssertEqual(body.deviceID, "device-example")
                XCTAssertEqual(body.transportKind, "https")
                XCTAssertEqual(body.challenge, self.challenge)
                let signature = try P256.Signing.ECDSASignature(derRepresentation: self.decodeHex(body.signatureDERHex))
                let message = Data("MyWardrobeHelper/v1/session\ndevice-example\n\(self.challenge)".utf8)
                XCTAssertTrue(key.publicKey.isValidSignature(signature, for: message))
                openings += 1
                return try self.lease(openings)
            case "/api/v1/device-sessions/session-example/heartbeat":
                XCTAssertTrue(request.value(forHTTPHeaderField: "Authorization") == self.bearer(openings))
                _ = try JSONDecoder().decode(RefreshDeviceSessionRequest.self, from: self.requestBody(request))
                return try self.json(200, self.session)
            case "/api/v1/items":
                XCTAssertTrue(request.value(forHTTPHeaderField: "Authorization") == self.bearer(openings))
                itemReads += 1
                return itemReads == 1
                    ? try self.failure("SESSION_EXPIRED")
                    : try self.json(200, ["items": []])
            case "/api/v1/device-sessions/session-example/close":
                XCTAssertTrue(request.value(forHTTPHeaderField: "Authorization") == self.bearer(openings))
                return (204, Data())
            default:
                throw URLError(.unsupportedURL)
            }
        }
        defer { ConnectionProtocol.handler = nil }
        _ = try await client.connect(baseURL: baseURL)
        _ = try await client.heartbeat(baseURL: baseURL)
        let items = try await client.fetchItems(baseURL: baseURL)
        XCTAssertTrue(items.isEmpty)
        XCTAssertEqual(openings, 2)
        XCTAssertEqual(itemReads, 2)
        try await client.disconnect(baseURL: baseURL)
        do {
            _ = try await client.fetchItems(baseURL: baseURL)
            XCTFail("Disconnect must require explicit reconnection")
        } catch APIClientError.sessionRequired {}
    }

    @MainActor
    func testMultipartAndMutationUseLeaseWithoutRetry() async throws {
        let (client, baseURL) = try await setup(key: P256.Signing.PrivateKey())
        var openings = 0
        var mutations = 0
        ConnectionProtocol.handler = { request in
            switch request.url?.path {
            case "/api/v1/device-sessions/challenge":
                return try self.json(200, ["challenge": self.challenge, "expires_in_seconds": 60])
            case "/api/v1/device-sessions/open":
                openings += 1
                return try self.lease(openings)
            case "/api/v1/items/item-example/media":
                XCTAssertEqual(request.timeoutInterval, 60)
                XCTAssertTrue(request.value(forHTTPHeaderField: "Authorization") == self.bearer(openings))
                XCTAssertEqual(request.httpMethod, "POST")
                XCTAssertTrue(request.value(forHTTPHeaderField: "Content-Type")?.hasPrefix("multipart/form-data;") == true)
                mutations += 1
                return try self.failure("SESSION_CLOSED")
            default:
                throw URLError(.unsupportedURL)
            }
        }
        defer { ConnectionProtocol.handler = nil }
        _ = try await client.connect(baseURL: baseURL)
        do {
            let source = try XCTUnwrap(Bundle(for: ConnectionTests.self).url(
                forResource: "swatch", withExtension: "png", subdirectory: "media"
            ))
            let file = try await PendingMediaUpload.stageFile(at: source, purpose: .item)
            _ = try await MediaUploadClient(client: client).uploadItemMedia(
                itemID: "item-example", uploads: [file], baseURL: baseURL, progressHandler: { _ in }
            )
            XCTFail("Expected the fixture to reject the mutation")
        } catch let error as APIClientError {
            XCTAssertEqual(error.serverBody?.code, "SESSION_CLOSED")
        }
        XCTAssertEqual(openings, 1)
        XCTAssertEqual(mutations, 1)
    }

    @MainActor
    func testPhotoAnalysisUsesAuthenticatedFileUploadAndKeepsGatewayTimeout() async throws {
        let (client, baseURL) = try await setup(key: P256.Signing.PrivateKey())
        var requests = 0
        ConnectionProtocol.handler = { request in
            switch request.url?.path {
            case "/api/v1/device-sessions/challenge":
                return try self.json(200, ["challenge": self.challenge, "expires_in_seconds": 60])
            case "/api/v1/device-sessions/open":
                return try self.lease(1)
            case "/api/v1/items/analyze-photo":
                XCTAssertEqual(request.httpMethod, "POST")
                XCTAssertEqual(request.timeoutInterval, 130)
                XCTAssertTrue(request.value(forHTTPHeaderField: "Authorization") == self.bearer(1))
                XCTAssertTrue(request.value(forHTTPHeaderField: "Content-Type")?.hasPrefix("multipart/form-data;") == true)
                XCTAssertGreaterThan(Int(request.value(forHTTPHeaderField: "Content-Length") ?? "") ?? 0, 0)
                requests += 1
                if requests == 1 {
                    return try self.json(200, ["suggestion": ["name": "Fixture suggestion", "summary": "Summary", "warnings": []]])
                }
                return try self.json(504, ["error": [
                    "code": "ANALYSIS_TIMEOUT", "message": "Photo analysis exceeded the deadline.",
                    "request_id": "analysis-fixture",
                ]])
            default:
                throw URLError(.unsupportedURL)
            }
        }
        defer { ConnectionProtocol.handler = nil }
        _ = try await client.connect(baseURL: baseURL)
        let url = try XCTUnwrap(Bundle(for: ConnectionTests.self).url(
            forResource: "swatch", withExtension: "jpg", subdirectory: "media"
        ))
        let source = try await PendingMediaUpload.stageFile(at: url, purpose: .photoAnalysis)
        let suggestion = try await client.analyzeItemPhoto(source, baseURL: baseURL)
        XCTAssertEqual(suggestion.name, "Fixture suggestion")
        XCTAssertEqual(requests, 1)

        do {
            _ = try await client.analyzeItemPhoto(source, baseURL: baseURL)
            XCTFail("Expected the server's structured analysis timeout")
        } catch let APIClientError.server(status, body) {
            XCTAssertEqual(status, 504)
            XCTAssertEqual(body.code, "ANALYSIS_TIMEOUT")
            XCTAssertEqual(body.requestID, "analysis-fixture")
        }
        XCTAssertEqual(requests, 2)
    }

    @MainActor
    func testLocalExpiryAndRejectedPinChangeNeverSendCredentials() async throws {
        var clock = now
        let (client, baseURL) = try await setup(key: P256.Signing.PrivateKey(), now: { clock })
        var requestPaths: [String] = []
        ConnectionProtocol.handler = { request in
            let path = try XCTUnwrap(request.url?.path)
            requestPaths.append(path)
            switch path {
            case "/api/v1/device-sessions/challenge":
                return try self.json(200, ["challenge": self.challenge, "expires_in_seconds": 60])
            case "/api/v1/device-sessions/open":
                return try self.lease(1)
            case "/api/v1/health":
                XCTAssertNil(request.value(forHTTPHeaderField: "Authorization"))
                throw URLError(.serverCertificateUntrusted)
            default:
                throw URLError(.unsupportedURL)
            }
        }
        defer { ConnectionProtocol.handler = nil }
        _ = try await client.connect(baseURL: baseURL)
        let changedPin = ServerProfile(
            displayName: "Unconfirmed change", baseURLString: baseURL.absoluteString,
            caFingerprint: String(repeating: "b", count: 64)
        )
        do {
            _ = try await client.verifyProfile(changedPin)
            XCTFail("Expected the certificate to be rejected")
        } catch APIClientError.serverTrustFailed {}
        let device = try await client.pairedDevice(baseURL: baseURL)
        XCTAssertEqual(device?.id, "device-example")

        clock = now.addingTimeInterval(91)
        do {
            try await client.deleteItem(id: "item-example", baseURL: baseURL)
            XCTFail("Expected a valid lease to be required for the mutation")
        } catch APIClientError.sessionRequired {}
        XCTAssertEqual(requestPaths, ["/api/v1/device-sessions/challenge", "/api/v1/device-sessions/open", "/api/v1/health"])
    }

    @MainActor
    func testRevocationStopsAutomaticAndManualRecoveryUntilRepair() async throws {
        let (client, baseURL) = try await setup(key: P256.Signing.PrivateKey())
        var openings = 0
        ConnectionProtocol.handler = { request in
            switch request.url?.path {
            case "/api/v1/device-sessions/challenge":
                return try self.json(200, ["challenge": self.challenge, "expires_in_seconds": 60])
            case "/api/v1/device-sessions/open":
                openings += 1
                return try self.lease(openings)
            case "/api/v1/items":
                return try self.failure("DEVICE_REVOKED")
            default:
                throw URLError(.unsupportedURL)
            }
        }
        defer { ConnectionProtocol.handler = nil }
        _ = try await client.connect(baseURL: baseURL)
        do {
            _ = try await client.fetchItems(baseURL: baseURL)
            XCTFail("Expected revocation")
        } catch let error as APIClientError {
            XCTAssertEqual(error.serverBody?.code, "DEVICE_REVOKED")
        }
        do {
            _ = try await client.connect(baseURL: baseURL)
            XCTFail("Expected explicit re-pairing")
        } catch let error as APIClientError {
            XCTAssertEqual(error.serverBody?.code, "DEVICE_REVOKED")
        }
        let requiresRepair = try await client.requiresRepair(baseURL: baseURL)
        XCTAssertTrue(requiresRepair)
        XCTAssertEqual(openings, 1)
    }

    @MainActor
    func testBoundedBackoffAndCancelledProfileSwitch() async throws {
        var delays: [Int] = []
        let (client, baseURL) = try await setup(key: P256.Signing.PrivateKey(), sleep: { delays.append($0) })
        var requests = 0
        ConnectionProtocol.handler = { _ in
            requests += 1
            throw URLError(.networkConnectionLost)
        }
        defer { ConnectionProtocol.handler = nil }
        do {
            _ = try await client.connect(baseURL: baseURL)
            XCTFail("Expected an exhausted reconnect")
        } catch let error as APIClientError {
            XCTAssertTrue(error.isTransientConnectionLoss)
        }
        XCTAssertEqual(delays, [1, 2, 4, 8])
        XCTAssertEqual(requests, 5)
        do {
            _ = try await client.heartbeat(baseURL: baseURL)
            XCTFail("Expected manual reconnect after the bounded attempt")
        } catch APIClientError.sessionRequired {}
        XCTAssertEqual(requests, 5)

        let enteredDelay = expectation(description: "began a cancellable retry delay")
        let (switchingClient, oldURL) = try await setup(key: P256.Signing.PrivateKey(), sleep: { _ in
            enteredDelay.fulfill()
            try await Task.sleep(for: .seconds(45))
        })
        let pending = Task { try await switchingClient.connect(baseURL: oldURL) }
        await fulfillment(of: [enteredDelay], timeout: 2)
        let otherURL = try await switchingClient.configure(
            ServerProfile(displayName: "Other", baseURLString: "https://other.fixture.invalid", caFingerprint: authorityPin)
        )
        do {
            _ = try await pending.value
            XCTFail("Expected the old profile operation to cancel")
        } catch is CancellationError {}
        let device = try await switchingClient.pairedDevice(baseURL: otherURL)
        XCTAssertNil(device)
        XCTAssertEqual(requests, 6)
    }

    @MainActor
    private func setup(
        key: P256.Signing.PrivateKey, sleep: @escaping (Int) async throws -> Void = { _ in },
        now: (() -> Date)? = nil
    ) async throws -> (APIClient, URL) {
        let origin = try ServerOrigin("https://wardrobe.fixture.invalid")
        let store = TrustedDeviceBundleStore(storage: MemoryCredentialStorage())
        try store.save(try bundle(key: key), scope: ServerConnection(origin: origin, fingerprint: authorityPin))
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [ConnectionProtocol.self]
        let transport = ServerTransport(
            store: store, makeSession: { _ in URLSession(configuration: config) }, sleep: sleep, now: now ?? { self.now }
        )
        let client = APIClient(transport: transport)
        let baseURL = try await client.configure(
            ServerProfile(displayName: "Fixture", baseURLString: origin.url.absoluteString, caFingerprint: authorityPin)
        )
        return (client, baseURL)
    }

    @MainActor
    private func bundle(key: P256.Signing.PrivateKey) throws -> TrustedDeviceBundleResponse {
        let data = try JSONSerialization.data(withJSONObject: [
            "device": ["id": "device-example", "display_name": "Test device", "certificate_fingerprint_sha256": "synthetic", "certificate_pem": "synthetic",
                       "status": "active", "paired_at": "2026-01-01 00:00:00"],
            "certificate_pem": "synthetic", "private_key_pem": key.pemRepresentation, "ca_certificate_pem": "synthetic",
        ])
        return try JSONDecoder().decode(TrustedDeviceBundleResponse.self, from: data)
    }

    private func requestBody(_ request: URLRequest) throws -> Data {
        if let body = request.httpBody { return body }
        let stream = try XCTUnwrap(request.httpBodyStream)
        stream.open()
        defer { stream.close() }
        var body = Data()
        var buffer = [UInt8](repeating: 0, count: 512)
        while true {
            let count = stream.read(&buffer, maxLength: buffer.count)
            guard count >= 0 else { throw stream.streamError ?? URLError(.cannotDecodeRawData) }
            if count == 0 { return body }
            body.append(contentsOf: buffer.prefix(count))
        }
    }

    private func decodeHex(_ hex: String) throws -> Data {
        var data = Data()
        var start = hex.startIndex
        while start < hex.endIndex {
            let end = try XCTUnwrap(hex.index(start, offsetBy: 2, limitedBy: hex.endIndex))
            data.append(try XCTUnwrap(UInt8(hex[start..<end], radix: 16)))
            start = end
        }
        return data
    }

    @MainActor
    private var session: [String: String] {
        ["id": "session-example", "device_id": "device-example", "status": "active", "transport_kind": "https",
         "started_at": "2026-01-01 00:00:00", "last_heartbeat_at": "2026-01-01 00:00:00", "expires_at": "2026-01-01 00:01:30"]
    }

    @MainActor
    private func bearer(_ sequence: Int) -> String { "Bearer " + token(sequence) }

    @MainActor
    private func token(_ sequence: Int) -> String { String(repeating: String(format: "%02x", sequence), count: 32) }

    @MainActor
    private func lease(_ sequence: Int) throws -> (Int, Data) {
        try json(201, ["session": session, "session_token": token(sequence)])
    }

    private func failure(_ code: String) throws -> (Int, Data) {
        try json(401, ["error": ["code": code, "message": "Test failure"]])
    }

    private func json(_ status: Int, _ value: Any) throws -> (Int, Data) {
        (status, try JSONSerialization.data(withJSONObject: value))
    }
}
