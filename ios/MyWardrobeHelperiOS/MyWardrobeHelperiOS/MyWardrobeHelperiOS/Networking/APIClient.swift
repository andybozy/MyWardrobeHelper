import Foundation

enum APIClientError: LocalizedError {
    case invalidBaseURL
    case nonRoutableBindAddress
    case deviceLoopbackAddress
    case invalidResponse
    case badStatusCode(Int)
    case serverMessage(String)
    case decoding(Error)
    case encoding(Error)
    case transport(Error)

    var errorDescription: String? {
        switch self {
        case .invalidBaseURL:
            return "Enter a valid backend URL such as http://192.168.1.10:8787."
        case .nonRoutableBindAddress:
            return "0.0.0.0 is only a backend bind address. Use the printed LAN URL such as http://192.168.1.10:8787 on iPhone or iPad."
        case .deviceLoopbackAddress:
            return "127.0.0.1 and localhost only work on the same Mac. On a physical iPhone or iPad, use your Mac's LAN URL such as http://192.168.1.10:8787."
        case .invalidResponse:
            return "The backend returned an unexpected response."
        case let .badStatusCode(code):
            return "The backend returned HTTP \(code)."
        case let .serverMessage(message):
            return message
        case let .decoding(error):
            return "The backend response could not be decoded: \(error.localizedDescription)"
        case let .encoding(error):
            return "The request body could not be encoded: \(error.localizedDescription)"
        case let .transport(error):
            return error.localizedDescription
        }
    }
}

struct APIClient {
    private let session: URLSession

    init(session: URLSession = .shared) {
        self.session = session
    }

    func normalizedBaseURL(from rawValue: String) throws -> URL {
        let trimmed = rawValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            throw APIClientError.invalidBaseURL
        }

        let candidate = trimmed.contains("://") ? trimmed : "http://\(trimmed)"
        guard var url = URL(string: candidate), url.scheme != nil, url.host != nil else {
            throw APIClientError.invalidBaseURL
        }

        if url.host == "0.0.0.0" {
            throw APIClientError.nonRoutableBindAddress
        }

        if url.path.isEmpty {
            url.append(path: "")
        }

        return url
    }

    func validateConnectionTarget(baseURL: URL) throws {
        guard let host = baseURL.host?.lowercased() else {
            throw APIClientError.invalidBaseURL
        }

        #if targetEnvironment(simulator)
        let runningOnSimulator = true
        #else
        let runningOnSimulator = false
        #endif

        if !runningOnSimulator && isLoopbackHost(host) {
            throw APIClientError.deviceLoopbackAddress
        }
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
        try await sendRequest(pathSegments: ["api", "v1", "health"], baseURL: baseURL)
    }

    func fetchServerInfo(baseURL: URL) async throws -> ServerInfoResponse {
        try await sendRequest(pathSegments: ["api", "v1", "server-info"], baseURL: baseURL)
    }

    func createPairingApproval(
        requestedDeviceName: String?,
        baseURL: URL
    ) async throws -> PairingApprovalResponse {
        let bodyData: Data
        do {
            bodyData = try JSONEncoder().encode(
                CreatePairingApprovalRequest(requestedDeviceName: requestedDeviceName)
            )
        } catch {
            throw APIClientError.encoding(error)
        }

        let approval: PairingApprovalResponse = try await sendRequest(
            pathSegments: ["api", "v1", "pairing-approvals"],
            method: "POST",
            bodyData: bodyData,
            baseURL: baseURL
        )
        return approval
    }

    func completePairing(
        pairingCode: String,
        displayName: String,
        baseURL: URL
    ) async throws -> TrustedDeviceBundleResponse {
        let bodyData: Data
        do {
            bodyData = try JSONEncoder().encode(
                CompletePairingRequest(
                    pairingCode: pairingCode,
                    displayName: displayName
                )
            )
        } catch {
            throw APIClientError.encoding(error)
        }

        let bundle: TrustedDeviceBundleResponse = try await sendRequest(
            pathSegments: ["api", "v1", "pairing", "complete"],
            method: "POST",
            bodyData: bodyData,
            baseURL: baseURL
        )
        return bundle
    }

    func openDeviceSession(
        deviceID: String,
        certificatePEM: String,
        transportKind: String,
        transportAddress: String?,
        baseURL: URL
    ) async throws -> DeviceSessionLeaseResponse {
        let bodyData: Data
        do {
            bodyData = try JSONEncoder().encode(
                OpenDeviceSessionRequest(
                    deviceID: deviceID,
                    certificatePEM: certificatePEM,
                    transportKind: transportKind,
                    transportAddress: transportAddress
                )
            )
        } catch {
            throw APIClientError.encoding(error)
        }

        let lease: DeviceSessionLeaseResponse = try await sendRequest(
            pathSegments: ["api", "v1", "device-sessions", "open"],
            method: "POST",
            bodyData: bodyData,
            baseURL: baseURL
        )
        return lease
    }

    func refreshDeviceSession(
        sessionID: String,
        sessionToken: String,
        baseURL: URL
    ) async throws -> DeviceSessionRecord {
        let bodyData: Data
        do {
            bodyData = try JSONEncoder().encode(
                RefreshDeviceSessionRequest(sessionToken: sessionToken)
            )
        } catch {
            throw APIClientError.encoding(error)
        }

        let session: DeviceSessionRecord = try await sendRequest(
            pathSegments: ["api", "v1", "device-sessions", sessionID, "heartbeat"],
            method: "POST",
            bodyData: bodyData,
            baseURL: baseURL
        )
        return session
    }

    func closeDeviceSession(
        sessionID: String,
        reason: String,
        baseURL: URL
    ) async throws {
        let bodyData: Data
        do {
            bodyData = try JSONEncoder().encode(CloseDeviceSessionRequest(reason: reason))
        } catch {
            throw APIClientError.encoding(error)
        }

        try await sendRequestWithoutResponse(
            pathSegments: ["api", "v1", "device-sessions", sessionID, "close"],
            method: "POST",
            bodyData: bodyData,
            baseURL: baseURL
        )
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
        requestBody: CreateItemRequest,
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

        do {
            let (data, response) = try await session.data(for: request)
            guard let httpResponse = response as? HTTPURLResponse else {
                throw APIClientError.invalidResponse
            }

            guard 200 ..< 300 ~= httpResponse.statusCode else {
                if let serverError = try? JSONDecoder().decode(ServerErrorEnvelope.self, from: data) {
                    throw APIClientError.serverMessage(serverError.error.message)
                }
                throw APIClientError.badStatusCode(httpResponse.statusCode)
            }

            do {
                let payload = try JSONDecoder().decode(ItemPhotoAnalysisResponse.self, from: data)
                return payload.suggestion
            } catch {
                throw APIClientError.decoding(error)
            }
        } catch let error as APIClientError {
            throw error
        } catch {
            throw APIClientError.transport(error)
        }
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

    private func sendRequest<Response: Decodable>(
        pathSegments: [String],
        method: String = "GET",
        bodyData: Data? = nil,
        baseURL: URL
    ) async throws -> Response {
        var url = baseURL
        pathSegments.forEach { segment in
            url.appendPathComponent(segment)
        }

        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 10)
        request.httpMethod = method

        if let bodyData {
            request.httpBody = bodyData
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }

        do {
            let (data, response) = try await session.data(for: request)
            guard let httpResponse = response as? HTTPURLResponse else {
                throw APIClientError.invalidResponse
            }

            guard 200 ..< 300 ~= httpResponse.statusCode else {
                if
                    let serverError = try? JSONDecoder().decode(ServerErrorEnvelope.self, from: data)
                {
                    throw APIClientError.serverMessage(serverError.error.message)
                }
                throw APIClientError.badStatusCode(httpResponse.statusCode)
            }

            do {
                let decoder = JSONDecoder()
                return try decoder.decode(Response.self, from: data)
            } catch {
                throw APIClientError.decoding(error)
            }
        } catch let error as APIClientError {
            throw error
        } catch {
            throw APIClientError.transport(error)
        }
    }

    private func sendRequestWithoutResponse(
        pathSegments: [String],
        method: String,
        bodyData: Data? = nil,
        baseURL: URL
    ) async throws {
        var url = baseURL
        pathSegments.forEach { segment in
            url.appendPathComponent(segment)
        }

        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 10)
        request.httpMethod = method

        if let bodyData {
            request.httpBody = bodyData
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }

        do {
            let (data, response) = try await session.data(for: request)
            guard let httpResponse = response as? HTTPURLResponse else {
                throw APIClientError.invalidResponse
            }

            guard 200 ..< 300 ~= httpResponse.statusCode else {
                if
                    let serverError = try? JSONDecoder().decode(ServerErrorEnvelope.self, from: data)
                {
                    throw APIClientError.serverMessage(serverError.error.message)
                }
                throw APIClientError.badStatusCode(httpResponse.statusCode)
            }
        } catch let error as APIClientError {
            throw error
        } catch {
            throw APIClientError.transport(error)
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
            Connection to \(baseURL.absoluteString) failed. If you are testing from a physical iPhone or iPad, use your Mac's LAN URL, make sure the backend is running in a LAN-accessible mode such as `cargo run --release`, and avoid 127.0.0.1 or 0.0.0.0.
            """
        case .notConnectedToInternet:
            return """
            The device appears to be offline. Make sure the iPhone or iPad is on the same local network as the backend machine before testing again.
            """
        default:
            return nil
        }
    }

    private func isLoopbackHost(_ host: String) -> Bool {
        host == "localhost" || host == "127.0.0.1" || host == "::1"
    }
}
