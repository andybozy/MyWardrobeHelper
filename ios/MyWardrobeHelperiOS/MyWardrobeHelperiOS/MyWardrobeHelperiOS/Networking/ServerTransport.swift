import CryptoKit
import Darwin
import Foundation
import Security

nonisolated struct ServerOrigin: Hashable, Sendable {
    let url: URL
    let scheme: String
    let host: String
    let port: Int
    let isLoopback: Bool

    static var platformAllowsLoopback: Bool {
        #if os(macOS) || targetEnvironment(simulator)
        true
        #else
        false
        #endif
    }

    init(_ rawValue: String, allowsLoopback: Bool = Self.platformAllowsLoopback) throws {
        let trimmed = rawValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.unicodeScalars.contains(where: {
            CharacterSet.whitespacesAndNewlines.contains($0) || CharacterSet.controlCharacters.contains($0)
        }), var components = URLComponents(string: trimmed),
            let scheme = components.scheme?.lowercased(), scheme == "https" || scheme == "http",
            let encodedHost = components.encodedHost?.lowercased(), !encodedHost.contains("%"),
            components.user == nil, components.password == nil, components.query == nil, components.fragment == nil,
            ["", "/"].contains(components.percentEncodedPath),
            !trimmed.contains("\\")
        else {
            throw APIClientError.invalidBaseURL
        }

        let host = encodedHost.trimmingCharacters(in: CharacterSet(charactersIn: "[]"))
        var ipv6 = in6_addr()
        var ipv4 = in_addr()
        let isIPv6 = inet_pton(AF_INET6, host, &ipv6) == 1
        let isIPv4 = inet_pton(AF_INET, host, &ipv4) == 1
        let canonicalHost: String
        let loopback: Bool
        if isIPv6 {
            let bytes = withUnsafeBytes(of: ipv6) { Array($0) }
            let mappedIPv4 = bytes.prefix(12) == Array(repeating: UInt8(0), count: 10) + [255, 255]
            guard bytes.contains(where: { $0 != 0 }),
                  !mappedIPv4 || bytes.dropFirst(12).contains(where: { $0 != 0 }) else {
                throw APIClientError.nonRoutableBindAddress
            }
            loopback = bytes.prefix(15).allSatisfy { $0 == 0 } && bytes[15] == 1
                || mappedIPv4 && bytes[12] == 127
            var presentation = [CChar](repeating: 0, count: Int(INET6_ADDRSTRLEN))
            guard inet_ntop(AF_INET6, &ipv6, &presentation, socklen_t(presentation.count)) != nil else {
                throw APIClientError.invalidBaseURL
            }
            canonicalHost = String(decoding: presentation.prefix { $0 != 0 }.map { UInt8(bitPattern: $0) }, as: UTF8.self)
        } else if isIPv4 {
            guard ipv4.s_addr != 0 else { throw APIClientError.nonRoutableBindAddress }
            loopback = UInt32(bigEndian: ipv4.s_addr) >> 24 == 127
            canonicalHost = host
        } else {
            let hostname = host.hasSuffix(".") ? String(host.dropLast()) : host
            let labels = hostname.split(separator: ".", omittingEmptySubsequences: false)
            let dnsLabel = #/^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/#
            guard !encodedHost.contains("["),
                  hostname.utf8.count <= 253,
                  labels.allSatisfy({ $0.wholeMatch(of: dnsLabel) != nil }),
                  labels.last?.first?.isLetter == true else {
                throw APIClientError.invalidBaseURL
            }
            loopback = hostname == "localhost"
            canonicalHost = hostname
        }

        let defaultPort = scheme == "https" ? 443 : 80
        let port = components.port ?? defaultPort
        guard (1...65535).contains(port) else { throw APIClientError.invalidBaseURL }
        guard !loopback || allowsLoopback else { throw APIClientError.deviceLoopbackAddress }
        guard scheme == "https" || loopback else { throw APIClientError.secureTransportRequired }

        components.scheme = scheme
        components.host = isIPv6 ? "[\(canonicalHost)]" : canonicalHost
        components.port = port == defaultPort ? nil : port
        components.path = ""
        guard let url = components.url else { throw APIClientError.invalidBaseURL }
        self.url = url
        self.scheme = scheme
        self.host = canonicalHost
        self.port = port
        self.isLoopback = loopback
    }

    func contains(_ url: URL) -> Bool {
        guard let components = URLComponents(url: url, resolvingAgainstBaseURL: false),
              components.user == nil, components.password == nil else { return false }
        let requestHost = components.host?.trimmingCharacters(in: CharacterSet(charactersIn: "[]"))
        return components.scheme == scheme && requestHost == host && (components.port ?? (scheme == "https" ? 443 : 80)) == port
    }
}

nonisolated struct ServerConnection: Equatable, Sendable {
    let origin: ServerOrigin
    let pin: String?

    init(origin: ServerOrigin, fingerprint: String?) throws {
        self.origin = origin
        if origin.scheme == "https" {
            let normalized = fingerprint?.lowercased().filter { $0 != ":" && !$0.isWhitespace }
            guard let normalized, normalized.wholeMatch(of: #/^[0-9a-f]{64}$/#) != nil else {
                throw APIClientError.trustFingerprintRequired
            }
            self.pin = normalized
        } else {
            self.pin = nil
        }
    }

    var keychainAccount: String {
        "v1|\(origin.scheme)|\(origin.host)|\(origin.port)|\(pin ?? "loopback")"
    }

    static func fingerprint(of der: Data) -> String {
        hex(SHA256.hash(data: der))
    }

    static func hex<S: Sequence>(_ bytes: S) -> String where S.Element == UInt8 {
        bytes.map { String(format: "%02x", $0) }.joined()
    }
}

nonisolated final class ServerTrustDelegate: NSObject, URLSessionDelegate, URLSessionTaskDelegate, Sendable {
    private let connection: ServerConnection

    init(connection: ServerConnection) {
        self.connection = connection
    }

    func urlSession(
        _ session: URLSession,
        didReceive challenge: URLAuthenticationChallenge,
        completionHandler: @escaping @Sendable (URLSession.AuthChallengeDisposition, URLCredential?) -> Void
    ) {
        let protectionSpace = challenge.protectionSpace
        let host = protectionSpace.host.trimmingCharacters(in: CharacterSet(charactersIn: "[]")).lowercased()
        guard protectionSpace.authenticationMethod == NSURLAuthenticationMethodServerTrust,
              host == connection.origin.host, protectionSpace.port == connection.origin.port,
              let trust = protectionSpace.serverTrust, validate(trust) else {
            completionHandler(.cancelAuthenticationChallenge, nil)
            return
        }
        completionHandler(.useCredential, URLCredential(trust: trust))
    }

    func urlSession(
        _ session: URLSession,
        task: URLSessionTask,
        willPerformHTTPRedirection response: HTTPURLResponse,
        newRequest request: URLRequest,
        completionHandler: @escaping @Sendable (URLRequest?) -> Void
    ) {
        // Credentials and mutations must never follow a redirect, including redirects on the same origin.
        completionHandler(nil)
    }

    func validate(_ trust: SecTrust) -> Bool {
        guard let pin = connection.pin,
              SecTrustSetNetworkFetchAllowed(trust, false) == errSecSuccess,
              let chain = SecTrustCopyCertificateChain(trust) as? [SecCertificate],
              let anchor = chain.first(where: { ServerConnection.fingerprint(of: SecCertificateCopyData($0) as Data) == pin }),
              SecTrustSetPolicies(trust, SecPolicyCreateSSL(true, connection.origin.host as CFString)) == errSecSuccess,
              SecTrustSetAnchorCertificates(trust, [anchor] as CFArray) == errSecSuccess,
              SecTrustSetAnchorCertificatesOnly(trust, true) == errSecSuccess
        else { return false }

        return SecTrustEvaluateWithError(trust, nil)
    }
}

nonisolated private final class UploadTaskDelegate: NSObject, URLSessionTaskDelegate, Sendable {
    private let progress: @Sendable (Int64) -> Void

    init(progress: @escaping @Sendable (Int64) -> Void) {
        self.progress = progress
    }

    func urlSession(
        _ session: URLSession, task: URLSessionTask, didSendBodyData bytesSent: Int64,
        totalBytesSent: Int64, totalBytesExpectedToSend: Int64
    ) {
        progress(totalBytesSent)
    }

    func urlSession(
        _ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
        newRequest request: URLRequest, completionHandler: @escaping @Sendable (URLRequest?) -> Void
    ) {
        completionHandler(nil)
    }
}

@MainActor
private final class UploadProgressReporter {
    private let total: Int64
    private let progress: @MainActor @Sendable (MediaUploadProgress) -> Void
    private var sent: Int64 = 0
    private var processing = false
    var finished = false

    init(total: Int64, progress: @escaping @MainActor @Sendable (MediaUploadProgress) -> Void) {
        self.total = total
        self.progress = progress
        progress(.sending(sent: 0, total: total))
    }

    func update(_ reported: Int64) {
        let bounded = min(reported, total)
        guard !finished, bounded > sent else { return }
        sent = bounded
        progress(.sending(sent: sent, total: total))
        if sent == total { markProcessing() }
    }

    func markProcessing() {
        guard !finished, !processing else { return }
        processing = true
        progress(.processing)
    }
}

@MainActor
final class ServerTransport {
    static let shared = ServerTransport()
    private static let retryDelays = [1, 2, 4, 8]

    private struct Context {
        let connection: ServerConnection
        let session: URLSession
        let epoch: UUID
    }

    private struct UploadExchange {
        let body: MultipartUpload
        let delegate: UploadTaskDelegate
    }

    private struct Opening {
        let id: UUID
        let task: Task<DeviceSessionLeaseResponse, Error>
    }

    private let store: TrustedDeviceBundleStore
    private let makeSession: (ServerConnection) -> URLSession
    private let sleep: (Int) async throws -> Void
    private let now: () -> Date
    private var context: Context?
    private var lease: DeviceSessionLeaseResponse?
    private var opening: Opening?
    private var reconnectAllowed = false
    private var terminalError: APIClientError?

    init(
        store: TrustedDeviceBundleStore,
        makeSession: @escaping (ServerConnection) -> URLSession,
        sleep: @escaping (Int) async throws -> Void = { try await Task.sleep(for: .seconds($0)) },
        now: @escaping () -> Date = Date.init
    ) {
        self.store = store
        self.makeSession = makeSession
        self.sleep = sleep
        self.now = now
    }

    private convenience init() {
        self.init(store: TrustedDeviceBundleStore(), makeSession: Self.makeURLSession)
    }

    private static func makeURLSession(connection: ServerConnection) -> URLSession {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.httpShouldSetCookies = false
        configuration.httpCookieStorage = nil
        configuration.urlCredentialStorage = nil
        configuration.connectionProxyDictionary = [
            kCFNetworkProxiesHTTPEnable as String: false,
            "HTTPSEnable": false,
            "SOCKSEnable": false,
            kCFNetworkProxiesProxyAutoConfigEnable as String: false,
            "ProxyAutoDiscoveryEnable": false,
        ]
        return URLSession(configuration: configuration, delegate: ServerTrustDelegate(connection: connection), delegateQueue: nil)
    }

    func configure(_ profile: ServerProfile) throws -> URL {
        let origin = try ServerOrigin(profile.baseURLString)
        let connection = try ServerConnection(origin: origin, fingerprint: profile.caFingerprint)
        if context?.connection != connection {
            reset(connection: connection)
            lease = nil
            reconnectAllowed = false
            terminalError = nil
        }
        return origin.url
    }

    func verifyProfile(_ profile: ServerProfile) async throws -> URL {
        let origin = try ServerOrigin(profile.baseURLString)
        let connection = try ServerConnection(origin: origin, fingerprint: profile.caFingerprint)
        if connection.pin != nil {
            let session = makeSession(connection)
            defer { session.invalidateAndCancel() }
            let url = origin.url.appending(path: "api/v1/health")
            let request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 10)
            let data = try await Self.fetch(request, session: session, pinned: true)
            let health: HealthResponse = try decode(data)
            guard health.status == "ok" else { throw APIClientError.invalidResponse }
        }
        try Task.checkCancellation()
        return origin.url
    }

    func suspend(baseURL: URL) {
        guard let context = try? currentContext(baseURL) else { return }
        reset(connection: context.connection)
    }

    private func reset(connection: ServerConnection) {
        context?.session.invalidateAndCancel()
        opening?.task.cancel()
        opening = nil
        context = Context(connection: connection, session: makeSession(connection), epoch: UUID())
    }

    func pairedDevice(baseURL: URL) throws -> TrustedDeviceRecord? {
        let context = try currentContext(baseURL)
        return try store.load(scope: context.connection)?.device
    }

    func requiresRepair(baseURL: URL) throws -> Bool {
        if terminalError?.requiresRepair == true {
            _ = try currentContext(baseURL)
            return true
        }
        return try pairedDevice(baseURL: baseURL) == nil && store.hasLegacyCredential()
    }

    func enroll(_ request: URLRequest, baseURL: URL) async throws -> TrustedDeviceBundleResponse {
        let context = try currentContext(baseURL)
        let data = try await perform(request, context: context)
        let bundle: TrustedDeviceBundleResponse = try decode(data)
        let privateKey = try Self.privateKey(bundle.privateKeyPEM)
        guard let leaf = Self.certificate(bundle.certificatePEM), let key = SecCertificateCopyKey(leaf),
              (SecKeyCopyExternalRepresentation(key, nil) as Data?) == privateKey.publicKey.x963Representation
        else { throw APIClientError.invalidDeviceCredential }
        if let pin = context.connection.pin {
            guard let authority = Self.certificate(bundle.caCertificatePEM),
                  ServerConnection.fingerprint(of: SecCertificateCopyData(authority) as Data) == pin else {
                throw APIClientError.serverTrustFailed
            }
        }
        try checkCurrent(context)
        try store.save(bundle, scope: context.connection)
        reset(connection: context.connection)
        terminalError = nil
        lease = nil
        reconnectAllowed = false
        return bundle
    }

    func connect(baseURL: URL) async throws -> DeviceSessionRecord {
        let context = try currentContext(baseURL)
        try checkTerminalError()
        reconnectAllowed = true
        return try await getLease(context).session
    }

    func heartbeat(baseURL: URL) async throws -> DeviceSessionRecord {
        let context = try currentContext(baseURL)
        try checkTerminalError()
        guard reconnectAllowed else { throw APIClientError.sessionRequired }
        if currentLease == nil {
            return try await getLease(context).session
        }
        let previous = try await getLease(context)
        do {
            let refreshed: DeviceSessionRecord = try await withReconnectDelays(context) {
                try await self.send(
                    ["device-sessions", previous.session.id, "heartbeat"], context: context,
                    body: RefreshDeviceSessionRequest(), bearer: previous.sessionToken
                )
            }
            if lease?.sessionToken == previous.sessionToken {
                lease = DeviceSessionLeaseResponse(session: refreshed, sessionToken: previous.sessionToken)
            }
            guard let record = currentLease?.session else { throw APIClientError.sessionRequired }
            return record
        } catch let error as APIClientError where error.canReopenLease {
            return try await replaceLease(previous, context: context).session
        }
    }

    func disconnect(baseURL: URL) async throws {
        let previousContext = try currentContext(baseURL)
        let previous = currentLease
        reconnectAllowed = false
        lease = nil
        reset(connection: previousContext.connection)
        let context = try currentContext(baseURL)
        guard let previous else { return }
        let request = try jsonRequest(
            ["device-sessions", previous.session.id, "close"], context: context,
            body: CloseDeviceSessionRequest(reason: "apple-manual-disconnect")
        )
        _ = try await perform(request, context: context, bearer: previous.sessionToken)
    }

    func forgetDevice(baseURL: URL) async throws {
        let context = try currentContext(baseURL)
        do {
            try store.clear(scope: context.connection)
        } catch {
            try? await disconnect(baseURL: baseURL)
            throw error
        }
        terminalError = nil
        try await disconnect(baseURL: baseURL)
    }

    func upload(
        _ request: URLRequest, body: MultipartUpload, baseURL: URL,
        progress: @escaping @MainActor @Sendable (MediaUploadProgress) -> Void
    ) async throws -> Data {
        try Task.checkCancellation()
        let reporter = UploadProgressReporter(total: body.byteCount, progress: progress)
        defer { reporter.finished = true }
        let delegate = UploadTaskDelegate { reported in
            Task { @MainActor in reporter.update(reported) }
        }
        let data = try await requestData(request, baseURL: baseURL, authorized: true, upload: UploadExchange(body: body, delegate: delegate))
        reporter.markProcessing()
        return data
    }

    func data(_ request: URLRequest, baseURL: URL, authorized: Bool) async throws -> Data {
        try await requestData(request, baseURL: baseURL, authorized: authorized, upload: nil)
    }

    private func requestData(
        _ request: URLRequest, baseURL: URL, authorized: Bool, upload: UploadExchange?
    ) async throws -> Data {
        let context = try currentContext(baseURL)
        guard authorized else {
            let response = try await perform(request, context: context)
            if terminalError?.isTrustFailure == true { terminalError = nil }
            return response
        }
        try checkTerminalError()
        // Writes require an active session and the user may submit again after reconnecting.
        let mayRetry = upload == nil && (request.httpMethod == "GET" || request.httpMethod == "HEAD")
        let previous: DeviceSessionLeaseResponse
        if mayRetry && reconnectAllowed {
            previous = try await getLease(context)
        } else if let currentLease {
            previous = currentLease
        } else {
            throw APIClientError.sessionRequired
        }
        do {
            return try await perform(request, context: context, bearer: previous.sessionToken, upload: upload)
        } catch let error as APIClientError where error.canReopenLease {
            if mayRetry {
                let renewed = try await replaceLease(previous, context: context)
                return try await perform(request, context: context, bearer: renewed.sessionToken)
            }
            discardLease(previous)
            throw error
        }
    }

    private var currentLease: DeviceSessionLeaseResponse? {
        guard let lease, lease.session.status == "active",
              let expiry = Self.sessionDateFormatter.date(from: lease.session.expiresAt), expiry > now() else { return nil }
        return lease
    }

    private static let sessionDateFormatter: DateFormatter = {
        let format = DateFormatter()
        format.locale = Locale(identifier: "en_US_POSIX")
        format.timeZone = TimeZone(secondsFromGMT: 0)
        format.dateFormat = "yyyy-MM-dd HH:mm:ss"
        return format
    }()

    private func currentContext(_ baseURL: URL) throws -> Context {
        let origin = try ServerOrigin(baseURL.absoluteString)
        guard let context, context.connection.origin == origin else { throw APIClientError.profileNotActive }
        return context
    }

    private func checkCurrent(_ context: Context) throws {
        try Task.checkCancellation()
        guard self.context?.epoch == context.epoch else { throw CancellationError() }
    }

    private func checkTerminalError() throws {
        if let terminalError { throw terminalError }
    }

    private func replaceLease(_ previous: DeviceSessionLeaseResponse, context: Context) async throws -> DeviceSessionLeaseResponse {
        try checkCurrent(context)
        discardLease(previous)
        return try await getLease(context)
    }

    private func discardLease(_ previous: DeviceSessionLeaseResponse) {
        if lease?.sessionToken == previous.sessionToken { lease = nil }
    }

    private func getLease(_ context: Context) async throws -> DeviceSessionLeaseResponse {
        try checkCurrent(context)
        try checkTerminalError()
        guard reconnectAllowed else { throw APIClientError.sessionRequired }
        if let currentLease { return currentLease }
        let pending: Opening
        let ownsOpening = opening == nil
        if let opening {
            pending = opening
        } else {
            let task = Task {
                try await withReconnectDelays(context) {
                    try await self.openLease(context)
                }
            }
            pending = Opening(id: UUID(), task: task)
            opening = pending
        }

        let result = await withTaskCancellationHandler {
            await pending.task.result
        } onCancel: {
            if ownsOpening { pending.task.cancel() }
        }
        if opening?.id == pending.id {
            opening = nil
            if !Task.isCancelled, self.context?.epoch == context.epoch, reconnectAllowed, terminalError == nil {
                switch result {
                case let .success(opened):
                    lease = opened
                case let .failure(error as APIClientError) where error.requiresRepair:
                    stopRecovery(error)
                case .failure:
                    break
                }
            }
        }
        try checkCurrent(context)
        try checkTerminalError()
        let opened = try result.get()
        guard reconnectAllowed else { throw APIClientError.sessionRequired }
        return opened
    }

    private func openLease(_ context: Context) async throws -> DeviceSessionLeaseResponse {
        guard let bundle = try store.load(scope: context.connection) else {
            if try store.hasLegacyCredential() { throw APIClientError.repairRequired }
            throw APIClientError.sessionRequired
        }

        let challenge: SessionChallengeResponse = try await send(
            ["device-sessions", "challenge"], context: context, body: SessionChallengeRequest(deviceID: bundle.device.id)
        )
        guard challenge.expiresInSeconds == 60, challenge.challenge.wholeMatch(of: #/^[0-9a-f]{64}$/#) != nil,
              !bundle.device.id.contains(where: { $0.isNewline }) else {
            throw APIClientError.invalidResponse
        }
        let material = Data("MyWardrobeHelper/v1/session\n\(bundle.device.id)\n\(challenge.challenge)".utf8)
        let signature = try Self.privateKey(bundle.privateKeyPEM).signature(for: material)
        let opened: DeviceSessionLeaseResponse = try await send(
            ["device-sessions", "open"], context: context,
            body: OpenDeviceSessionRequest(
                deviceID: bundle.device.id, challenge: challenge.challenge,
                signatureDERHex: ServerConnection.hex(signature.derRepresentation),
                transportKind: context.connection.origin.scheme, transportAddress: nil
            )
        )
        guard opened.session.deviceID == bundle.device.id, opened.session.status == "active",
              opened.sessionToken.wholeMatch(of: #/^[0-9a-f]{64}$/#) != nil,
              Self.sessionDateFormatter.date(from: opened.session.expiresAt).map({ $0 > now() }) == true else {
            throw APIClientError.invalidResponse
        }
        return opened
    }

    private static func privateKey(_ pem: String) throws -> P256.Signing.PrivateKey {
        do {
            return try P256.Signing.PrivateKey(pemRepresentation: pem)
        } catch {
            throw APIClientError.invalidDeviceCredential
        }
    }

    private static func certificate(_ pem: String) -> SecCertificate? {
        let lines = pem.split(whereSeparator: \.isNewline).map {
            $0.trimmingCharacters(in: .whitespaces)
        }
        guard lines.first == "-----BEGIN CERTIFICATE-----", lines.last == "-----END CERTIFICATE-----",
              let der = Data(base64Encoded: lines.dropFirst().dropLast().joined()) else { return nil }
        return SecCertificateCreateWithData(nil, der as CFData)
    }

    private func withReconnectDelays<T>(_ context: Context, operation: () async throws -> T) async throws -> T {
        for delay in Self.retryDelays {
            try checkCurrent(context)
            do {
                return try await operation()
            } catch let error as APIClientError where error.isTransientConnectionLoss {
                try await sleep(delay)
            }
        }
        try checkCurrent(context)
        do {
            return try await operation()
        } catch let error as APIClientError where error.isTransientConnectionLoss {
            reconnectAllowed = false
            throw error
        }
    }

    private func jsonRequest(
        _ path: [String], context: Context, body: some Encodable
    ) throws -> URLRequest {
        var url = context.connection.origin.url
        (["api", "v1"] + path).forEach { url.appendPathComponent($0) }
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 10)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        do {
            request.httpBody = try JSONEncoder().encode(body)
        } catch {
            throw APIClientError.encoding(error)
        }
        return request
    }

    private func send<T: Decodable>(
        _ path: [String], context: Context, body: some Encodable, bearer: String? = nil
    ) async throws -> T {
        let request = try jsonRequest(path, context: context, body: body)
        let data = try await perform(request, context: context, bearer: bearer)
        return try decode(data)
    }

    private func decode<T: Decodable>(_ data: Data) throws -> T {
        do {
            return try JSONDecoder().decode(T.self, from: data)
        } catch {
            throw APIClientError.decoding(error)
        }
    }

    private func perform(
        _ original: URLRequest, context: Context, bearer: String? = nil, upload: UploadExchange? = nil
    ) async throws -> Data {
        try checkCurrent(context)
        guard let url = original.url, context.connection.origin.contains(url) else {
            throw APIClientError.profileNotActive
        }
        var request = original
        if let bearer {
            request.setValue("Bearer \(bearer)", forHTTPHeaderField: "Authorization")
        }
        do {
            let data = try await Self.fetch(request, session: context.session, pinned: context.connection.pin != nil, upload: upload)
            try checkCurrent(context)
            return data
        } catch {
            try checkCurrent(context)
            if let error = error as? APIClientError, error.requiresRepair || error.isTrustFailure {
                stopRecovery(error)
            }
            throw error
        }
    }

    private func stopRecovery(_ error: APIClientError) {
        terminalError = error
        reconnectAllowed = false
        lease = nil
        opening?.task.cancel()
        opening = nil
    }

    private static func fetch(
        _ request: URLRequest, session: URLSession, pinned: Bool, upload: UploadExchange? = nil
    ) async throws -> Data {
        do {
            let (data, response): (Data, URLResponse)
            if let upload {
                (data, response) = try await session.upload(for: request, fromFile: upload.body.fileURL, delegate: upload.delegate)
            } else {
                (data, response) = try await session.data(for: request)
            }
            guard let response = response as? HTTPURLResponse else { throw APIClientError.invalidResponse }
            guard 200 ..< 300 ~= response.statusCode else {
                throw APIClientError.rejection(data, response: response)
            }
            return data
        } catch let error as APIClientError {
            throw error
        } catch {
            try Task.checkCancellation()
            if let urlError = error as? URLError, pinned,
               [.cancelled, .secureConnectionFailed, .serverCertificateHasBadDate, .serverCertificateUntrusted,
                .serverCertificateHasUnknownRoot, .serverCertificateNotYetValid].contains(urlError.code) {
                throw APIClientError.serverTrustFailed
            }
            throw APIClientError.transport(error)
        }
    }
}
