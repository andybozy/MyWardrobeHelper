import Foundation
import XCTest

private func fixture(_ key: String) throws -> Data {
    let url = try XCTUnwrap(Bundle(for: ContractTests.self).url(
        forResource: "v1", withExtension: "json", subdirectory: "contracts"
    ))
    let entries = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
    return try JSONSerialization.data(withJSONObject: XCTUnwrap(entries[key]))
}

private final class FixtureProtocol: URLProtocol {
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        do {
            let url = try XCTUnwrap(request.url)
            XCTAssertTrue(["fixture.invalid", "error.fixture.invalid"].contains(url.host))
            XCTAssertEqual(request.httpMethod, "GET")
            let key: String
            let status: Int
            guard url.path == "/api/v1/health" else { throw URLError(.unsupportedURL) }
            (key, status) = url.host == "error.fixture.invalid" ? ("error", 400) : ("legacy_health", 200)
            let response = try XCTUnwrap(HTTPURLResponse(
                url: url, statusCode: status, httpVersion: nil,
                headerFields: ["Content-Type": "application/json", "X-Request-ID": "example-request"]
            ))
            client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
            client?.urlProtocol(self, didLoad: try fixture(key))
            client?.urlProtocolDidFinishLoading(self)
        } catch {
            client?.urlProtocol(self, didFailWithError: error)
        }
    }

    override func stopLoading() {}
}

final class ContractTests: XCTestCase {
    func testSuggestionAndCollections() throws {
        let decoder = JSONDecoder()
        let suggestion = try decoder.decode(ItemPhotoAnalysisResponse.self, from: fixture("suggestion")).suggestion
        XCTAssertEqual(suggestion.recordedUseDates, ["2024-02-29"])
        XCTAssertEqual(suggestion.lifecycleState, "active")
        XCTAssertEqual(suggestion.provenanceType, "second-hand")
        XCTAssertEqual(suggestion.purchasePrice, 24.5)
        XCTAssertEqual(suggestion.needsRepair, false)
        XCTAssertNil(suggestion.brand)
        XCTAssertNil(suggestion.fitNotes)
        XCTAssertEqual(try decoder.decode(ItemsListResponse.self, from: fixture("items")).items, [])
        XCTAssertEqual(try decoder.decode(ItemMediaListResponse.self, from: fixture("media")).media, [])
    }

    func testErrorCompatibility() throws {
        let decoder = JSONDecoder()
        let current = try decoder.decode(ServerErrorEnvelope.self, from: fixture("error")).error
        let legacy = try decoder.decode(ServerErrorEnvelope.self, from: fixture("legacy_error")).error
        XCTAssertEqual(current.code, "INVALID_REQUEST")
        XCTAssertEqual(current.message, "Nome richiesto.")
        XCTAssertEqual(current.details?["field"], .string("name"))
        XCTAssertEqual(current.requestID, "example-request")
        XCTAssertEqual(legacy.code, "ITEM_NOT_FOUND")
        XCTAssertNil(legacy.requestID)
    }

    @MainActor
    func testInjectedTransportReadsHealth() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [FixtureProtocol.self]
        let transport = ServerTransport(
            store: TrustedDeviceBundleStore(storage: MemoryCredentialStorage()),
            makeSession: { _ in URLSession(configuration: config) }
        )
        let client = APIClient(transport: transport)
        let pin = String(repeating: "a", count: 64)
        let url = try await client.configure(ServerProfile(displayName: "Fixture", baseURLString: "https://fixture.invalid", caFingerprint: pin))
        let health = try await client.fetchHealth(baseURL: url)
        XCTAssertEqual(health.status, "ok")
        let current = try JSONDecoder().decode(HealthResponse.self, from: fixture("health"))
        XCTAssertEqual(current, health)
        let errorURL = try await client.configure(ServerProfile(displayName: "Error fixture", baseURLString: "https://error.fixture.invalid", caFingerprint: pin))
        do {
            _ = try await client.fetchHealth(baseURL: errorURL)
            XCTFail("Expected the fixture server to reject this request")
        } catch let APIClientError.server(status, body) {
            XCTAssertEqual(status, 400)
            XCTAssertEqual(body.code, "INVALID_REQUEST")
            XCTAssertEqual(body.details?["field"], .string("name"))
            XCTAssertEqual(body.requestID, "example-request")
        }
    }

    func testEditedFormEmitsOnlyChangedFieldsIncludingNull() throws {
        let decoder = JSONDecoder()
        let before = try decoder.decode(WardrobeItem.self, from: fixture("item_before_edit"))
        let edited = try decoder.decode(CreateItemRequest.self, from: fixture("edited_item"))
        let patch = try ItemPatchRequest(original: before, edited: edited)
        let encoded = try decoder.decode([String: JSONValue].self, from: JSONEncoder().encode(patch))
        XCTAssertEqual(encoded, try decoder.decode([String: JSONValue].self, from: fixture("patch")))
    }

    func testUnchangedListPreservesEntriesContainingCommas() {
        let saved = ["hem, left", "lining"]
        let displayed = saved.joined(separator: ", ")
        XCTAssertEqual(ItemFormValidator.splitList(displayed, preserving: saved), saved)
        XCTAssertEqual(ItemFormValidator.splitList("seam, lining", preserving: saved), ["seam", "lining"])
        XCTAssertEqual(ItemFormValidator.splitList("", preserving: saved), [])
    }

    func testHeartbeatAcceptsOnlyAnEmptyObject() throws {
        let heartbeat = try JSONDecoder().decode(RefreshDeviceSessionRequest.self, from: fixture("heartbeat"))
        let object = try JSONDecoder().decode([String: JSONValue].self, from: JSONEncoder().encode(heartbeat))
        XCTAssertEqual(object, [:])
        XCTAssertThrowsError(try JSONDecoder().decode(RefreshDeviceSessionRequest.self, from: fixture("invalid_heartbeat")))
    }

    func testSessionAndLegacySuggestionFixtures() throws {
        let decoder = JSONDecoder()
        let challenge = try decoder.decode(SessionChallengeResponse.self, from: fixture("challenge_response"))
        let proof = try decoder.decode(OpenDeviceSessionRequest.self, from: fixture("open_request"))
        XCTAssertEqual(challenge.expiresInSeconds, 60)
        XCTAssertEqual(proof.challenge, challenge.challenge)
        XCTAssertEqual(try decoder.decode(OpenDeviceSessionRequest.self, from: JSONEncoder().encode(proof)), proof)
        let lease = try decoder.decode(DeviceSessionLeaseResponse.self, from: fixture("lease"))
        XCTAssertEqual(lease.session.deviceID, proof.deviceID)
        let legacy = try decoder.decode(ItemPhotoAnalysisSuggestion.self, from: Data(#"{"summary":"Legacy"}"#.utf8))
        XCTAssertEqual(legacy.recordedUseDates, [])
        XCTAssertEqual(legacy.warnings, [])
        XCTAssertEqual(try decoder.decode(ServerInfoResponse.self, from: fixture("server_info")).itemCount, 2)
    }
}
