import Foundation

nonisolated enum APIClientError: LocalizedError {
    case invalidBaseURL
    case nonRoutableBindAddress
    case deviceLoopbackAddress
    case secureTransportRequired
    case trustFingerprintRequired
    case serverTrustFailed
    case profileNotActive
    case invalidDeviceCredential
    case repairRequired
    case sessionRequired
    case invalidResponse
    case badStatusCode(Int)
    case server(status: Int, body: ServerErrorBody)
    case decoding(Error)
    case encoding(Error)
    case transport(Error)

    @MainActor
    static func rejection(_ data: Data, response: HTTPURLResponse) -> APIClientError {
        guard var body = try? JSONDecoder().decode(ServerErrorEnvelope.self, from: data).error else {
            return .badStatusCode(response.statusCode)
        }
        if body.requestID == nil {
            body.requestID = response.value(forHTTPHeaderField: "X-Request-ID")
        }
        return .server(status: response.statusCode, body: body)
    }

    var serverBody: ServerErrorBody? {
        if case let .server(_, body) = self { return body }
        return nil
    }

    var requiresRepair: Bool {
        switch self {
        case .repairRequired, .invalidDeviceCredential:
            return true
        case let .server(status, body):
            return status == 401 && ["DEVICE_REVOKED", "REPAIR_REQUIRED", "SESSION_PROOF_INVALID"].contains(body.code)
        default:
            return false
        }
    }

    var canReopenLease: Bool {
        guard case let .server(status, body) = self, status == 401 else { return false }
        return ["SESSION_EXPIRED", "SESSION_CLOSED"].contains(body.code)
    }

    var isTrustFailure: Bool {
        if case .serverTrustFailed = self { return true }
        return false
    }

    var isTransientConnectionLoss: Bool {
        guard case let .transport(error) = self, let error = error as? URLError else { return false }
        return [.timedOut, .cannotFindHost, .cannotConnectToHost, .networkConnectionLost, .notConnectedToInternet].contains(error.code)
    }

    var errorDescription: String? {
        switch self {
        case .invalidBaseURL:
            return "Enter a backend origin such as https://wardrobe.local:8787."
        case .nonRoutableBindAddress:
            return "Enter the server’s actual host name or IP address."
        case .deviceLoopbackAddress:
            return "On a physical iPhone or iPad, enter your Mac’s HTTPS LAN address."
        case .secureTransportRequired:
            return "Use HTTPS for a server outside this Mac."
        case .trustFingerprintRequired:
            return "Enter the server CA’s SHA-256 fingerprint from your local operator."
        case .serverTrustFailed:
            return "The server’s identity could not be verified. Check its address and CA fingerprint with your local operator."
        case .profileNotActive:
            return "Save and activate this server profile in Connection."
        case .invalidDeviceCredential, .repairRequired:
            return "This device needs a new pairing code from the local operator."
        case .sessionRequired:
            return "Connect a paired device session to continue."
        case .invalidResponse:
            return "The backend returned an unexpected response."
        case let .badStatusCode(code):
            return "The backend returned HTTP \(code)."
        case let .server(_, body):
            return body.message
        case let .decoding(error):
            return "The backend response could not be decoded: \(error.localizedDescription)"
        case let .encoding(error):
            return "The request body could not be encoded: \(error.localizedDescription)"
        case let .transport(error):
            return error.localizedDescription
        }
    }
}

@MainActor
struct APIClient {
    private let transport: ServerTransport

    init(transport: ServerTransport) {
        self.transport = transport
    }

    init() {
        self.init(transport: .shared)
    }

    func normalizedBaseURL(from rawValue: String) throws -> URL {
        try ServerOrigin(rawValue).url
    }

    func validateConnectionTarget(baseURL: URL) throws {
        _ = try ServerOrigin(baseURL.absoluteString)
    }

    func configure(_ profile: ServerProfile) async throws -> URL {
        try transport.configure(profile)
    }

    func verifyProfile(_ profile: ServerProfile) async throws -> URL {
        try await transport.verifyProfile(profile)
    }

    func pairedDevice(baseURL: URL) async throws -> TrustedDeviceRecord? {
        try transport.pairedDevice(baseURL: baseURL)
    }

    func requiresRepair(baseURL: URL) async throws -> Bool {
        try transport.requiresRepair(baseURL: baseURL)
    }

    func connect(baseURL: URL) async throws -> DeviceSessionRecord {
        try await transport.connect(baseURL: baseURL)
    }

    func heartbeat(baseURL: URL) async throws -> DeviceSessionRecord {
        try await transport.heartbeat(baseURL: baseURL)
    }

    func suspend(baseURL: URL) async {
        transport.suspend(baseURL: baseURL)
    }

    func disconnect(baseURL: URL) async throws {
        try await transport.disconnect(baseURL: baseURL)
    }

    func forgetDevice(baseURL: URL) async throws {
        try await transport.forgetDevice(baseURL: baseURL)
    }

    func connectionMessage(for baseURL: URL, error: Error) -> String {
        if let clientError = error as? APIClientError {
            if let message = troubleshootingMessage(for: baseURL, clientError: clientError) {
                return message
            }
            return clientError.errorDescription ?? clientError.localizedDescription
        }

        return (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
    }

    func fetchHealth(baseURL: URL) async throws -> HealthResponse {
        try await sendRequest(pathSegments: ["api", "v1", "health"], baseURL: baseURL, authorized: false)
    }

    func fetchServerInfo(baseURL: URL) async throws -> ServerInfoResponse {
        try await sendRequest(pathSegments: ["api", "v1", "server-info"], baseURL: baseURL)
    }

    func completePairing(
        pairingCode: String,
        displayName: String,
        baseURL: URL
    ) async throws -> TrustedDeviceBundleResponse {
        let body = CompletePairingRequest(pairingCode: pairingCode, displayName: displayName)
        let bodyData: Data
        do {
            bodyData = try JSONEncoder().encode(body)
        } catch {
            throw APIClientError.encoding(error)
        }
        let request = jsonRequest(
            pathSegments: ["api", "v1", "pairing", "complete"],
            method: "POST", bodyData: bodyData, baseURL: baseURL
        )
        return try await transport.enroll(request, baseURL: baseURL)
    }

    func fetchItems(baseURL: URL) async throws -> [WardrobeItem] {
        let response: ItemsListResponse = try await sendRequest(
            pathSegments: ["api", "v1", "items"],
            baseURL: baseURL
        )
        return response.items
    }

    func fetchItem(id: String, baseURL: URL) async throws -> WardrobeItem {
        try await sendRequest(pathSegments: ["api", "v1", "items", id], baseURL: baseURL)
    }

    func deleteItem(id: String, baseURL: URL) async throws {
        try await sendRequestWithoutResponse(
            pathSegments: ["api", "v1", "items", id],
            method: "DELETE",
            baseURL: baseURL
        )
    }

    func createItem(_ requestBody: CreateItemRequest, baseURL: URL) async throws -> WardrobeItem {
        let bodyData: Data
        do {
            bodyData = try JSONEncoder().encode(requestBody)
        } catch {
            throw APIClientError.encoding(error)
        }

        let item: WardrobeItem = try await sendRequest(
            pathSegments: ["api", "v1", "items"],
            method: "POST",
            bodyData: bodyData,
            baseURL: baseURL
        )
        return item
    }

    func updateItem(
        id: String,
        requestBody: ItemPatchRequest,
        baseURL: URL
    ) async throws -> WardrobeItem {
        let bodyData: Data
        do {
            bodyData = try JSONEncoder().encode(requestBody)
        } catch {
            throw APIClientError.encoding(error)
        }

        let item: WardrobeItem = try await sendRequest(
            pathSegments: ["api", "v1", "items", id],
            method: "PATCH",
            bodyData: bodyData,
            baseURL: baseURL
        )
        return item
    }

    func analyzeItemPhoto(
        _ upload: PendingMediaUpload,
        baseURL: URL
    ) async throws -> ItemPhotoAnalysisSuggestion {
        var url = baseURL
        ["api", "v1", "items", "analyze-photo"].forEach { segment in
            url.appendPathComponent(segment)
        }

        let boundary = "MyWardrobeHelperAnalyzeBoundary-\(UUID().uuidString)"
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.setValue("multipart/form-data; boundary=\(boundary)", forHTTPHeaderField: "Content-Type")
        request.httpBody = multipartBody(for: upload, boundary: boundary)

        let data = try await performAuthorizedRequest(request, baseURL: baseURL)
        let payload: ItemPhotoAnalysisResponse = try decode(data)
        return payload.suggestion
    }

    func fetchItemSuggestionBootstrap(
        baseURL: URL
    ) async throws -> ItemSuggestionBootstrapResponse {
        try await sendRequest(
            pathSegments: ["api", "v1", "items", "suggestion-bootstrap"],
            baseURL: baseURL
        )
    }

    func importItemSuggestion(
        content: String,
        baseURL: URL
    ) async throws -> ItemPhotoAnalysisSuggestion {
        let bodyData: Data
        do {
            bodyData = try JSONEncoder().encode(ImportItemSuggestionRequest(content: content))
        } catch {
            throw APIClientError.encoding(error)
        }

        let payload: ItemPhotoAnalysisResponse = try await sendRequest(
            pathSegments: ["api", "v1", "items", "import-suggestion"],
            method: "POST",
            bodyData: bodyData,
            baseURL: baseURL
        )
        return payload.suggestion
    }

    func fetchItemMedia(itemID: String, baseURL: URL) async throws -> [ItemMediaRecord] {
        let response: ItemMediaListResponse = try await sendRequest(
            pathSegments: ["api", "v1", "items", itemID, "media"],
            baseURL: baseURL
        )
        return response.media
    }

    func deleteItemMedia(itemID: String, mediaID: String, baseURL: URL) async throws {
        try await sendRequestWithoutResponse(
            pathSegments: ["api", "v1", "items", itemID, "media", mediaID],
            method: "DELETE",
            baseURL: baseURL
        )
    }

    func resolvePhysicalTag(
        tagType: String,
        externalIdentifier: String,
        baseURL: URL
    ) async throws -> ResolvedPhysicalTagResponse {
        let bodyData: Data
        do {
            bodyData = try JSONEncoder().encode(
                ResolvePhysicalTagRequest(
                    tagType: tagType,
                    externalIdentifier: externalIdentifier
                )
            )
        } catch {
            throw APIClientError.encoding(error)
        }

        let resolved: ResolvedPhysicalTagResponse = try await sendRequest(
            pathSegments: ["api", "v1", "tags", "resolve"],
            method: "POST",
            bodyData: bodyData,
            baseURL: baseURL
        )
        return resolved
    }

    func performAuthorizedRequest(_ request: URLRequest, baseURL: URL) async throws -> Data {
        try await transport.data(request, baseURL: baseURL, authorized: true)
    }

    private func sendRequest<Response: Decodable>(
        pathSegments: [String],
        method: String = "GET",
        bodyData: Data? = nil,
        baseURL: URL,
        authorized: Bool = true
    ) async throws -> Response {
        let request = jsonRequest(pathSegments: pathSegments, method: method, bodyData: bodyData, baseURL: baseURL)
        let data = try await transport.data(request, baseURL: baseURL, authorized: authorized)
        return try decode(data)
    }

    private func sendRequestWithoutResponse(
        pathSegments: [String], method: String, bodyData: Data? = nil, baseURL: URL
    ) async throws {
        let request = jsonRequest(pathSegments: pathSegments, method: method, bodyData: bodyData, baseURL: baseURL)
        _ = try await performAuthorizedRequest(request, baseURL: baseURL)
    }

    private func jsonRequest(pathSegments: [String], method: String, bodyData: Data?, baseURL: URL) -> URLRequest {
        var url = baseURL
        pathSegments.forEach { url.appendPathComponent($0) }

        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 10)
        request.httpMethod = method
        if let bodyData {
            request.httpBody = bodyData
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        return request
    }

    private func decode<Response: Decodable>(_ data: Data) throws -> Response {
        do {
            return try JSONDecoder().decode(Response.self, from: data)
        } catch {
            throw APIClientError.decoding(error)
        }
    }

    private func multipartBody(for upload: PendingMediaUpload, boundary: String) -> Data {
        var body = Data()
        let lineBreak = "\r\n"

        body.append(Data("--\(boundary)\(lineBreak)".utf8))
        body.append(Data("Content-Disposition: form-data; name=\"file\"; filename=\"\(upload.fileName)\"\(lineBreak)".utf8))
        body.append(Data("Content-Type: \(upload.mimeType)\(lineBreak)\(lineBreak)".utf8))
        body.append(upload.data)
        body.append(Data(lineBreak.utf8))
        body.append(Data("--\(boundary)--\(lineBreak)".utf8))

        return body
    }

    private func troubleshootingMessage(
        for baseURL: URL,
        clientError: APIClientError
    ) -> String? {
        guard case let .transport(error) = clientError, let urlError = error as? URLError else {
            return nil
        }

        switch urlError.code {
        case .timedOut, .cannotConnectToHost, .cannotFindHost, .networkConnectionLost:
            return """
            Connection to \(baseURL.absoluteString) failed. Check that the backend is running and this device can reach its saved address.
            """
        case .notConnectedToInternet:
            return """
            The device appears to be offline. Connect it to the same network as the backend.
            """
        default:
            return nil
        }
    }

}
