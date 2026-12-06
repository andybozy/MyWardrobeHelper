import Combine
import Foundation

@MainActor
final class ConnectionViewModel: ObservableObject {
    @Published private(set) var profile: ServerProfile
    @Published var draftDisplayName: String
    @Published var draftURL: String
    @Published var healthResponse: HealthResponse?
    @Published var serverInfoResponse: ServerInfoResponse?
    @Published var connectionMessage = "Connection test has not run yet."
    @Published var saveMessage = "The backend remains the source of truth."
    @Published var pairingDisplayName: String
    @Published var pairingCode = ""
    @Published var pairedDevice: TrustedDeviceRecord?
    @Published var activeSession: DeviceSessionRecord?
    @Published var pairingMessage = "No trusted device is paired yet."
    @Published var sessionMessage = "No trusted session is active."
    @Published var isTesting = false
    @Published var isCompletingPairing = false
    @Published var isManagingTrustedSession = false
    @Published var lastCheckedAt: Date?

    private let profileStore: ServerProfileStore
    private let apiClient: APIClient
    private let bundleStore: TrustedDeviceBundleStore
    private var trustedDeviceBundle: TrustedDeviceBundleResponse?
    private var activeSessionToken: String?
    private var heartbeatTask: Task<Void, Never>?

    private static let heartbeatIntervalNanoseconds: UInt64 = 45_000_000_000

    init(
        profileStore: ServerProfileStore,
        apiClient: APIClient,
        bundleStore: TrustedDeviceBundleStore
    ) {
        self.profileStore = profileStore
        self.apiClient = apiClient
        self.bundleStore = bundleStore
        let savedProfile = profileStore.load()
        self.profile = savedProfile
        self.draftDisplayName = savedProfile.displayName
        self.draftURL = savedProfile.baseURLString
        self.pairingDisplayName = ApplePlatform.deviceName

        restoreStoredTrustedDevice()
    }

    convenience init() {
        self.init(
            profileStore: ServerProfileStore(),
            apiClient: APIClient(),
            bundleStore: TrustedDeviceBundleStore()
        )
    }

    var canTestConnection: Bool {
        !profile.baseURLString.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    var canCompletePairing: Bool {
        canTestConnection
            && !pairingCode.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && !pairingDisplayName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    var canReconnectTrustedSession: Bool {
        canTestConnection && trustedDeviceBundle != nil
    }

    func saveProfile() {
        do {
            let baseURL = try apiClient.normalizedBaseURL(from: draftURL)
            try validateConnectionTarget(baseURL)
            let newURL = baseURL.absoluteString.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
            if profile.baseURLString != newURL {
                suspendTrustedSessionHeartbeat()
                activeSession = nil
                activeSessionToken = nil
                trustedDeviceBundle = nil
                pairedDevice = nil
                pairingCode = ""
                healthResponse = nil
                serverInfoResponse = nil
                lastCheckedAt = nil
                connectionMessage = "Test the saved profile to check the connection."
                pairingMessage = "Enter the code issued by the server operator."
                sessionMessage = "No trusted session is active."
            }
            profile = ServerProfile(displayName: normalizedOptional(draftDisplayName) ?? "Wardrobe", baseURLString: newURL)
            draftDisplayName = profile.displayName
            draftURL = profile.baseURLString
            profileStore.save(profile)
            saveMessage = "Saved \(profile.displayName) at \(profile.baseURLString)."
        } catch {
            saveMessage = userVisibleMessage(for: error)
        }
    }

    func testConnection() async {
        guard canTestConnection else {
            connectionMessage = "Enter a backend URL first."
            return
        }

        isTesting = true
        defer { isTesting = false }

        do {
            let baseURL = try apiClient.normalizedBaseURL(from: profile.baseURLString)
            try validateConnectionTarget(baseURL)
            let health = try await apiClient.fetchHealth(baseURL: baseURL)
            let serverInfo = try await apiClient.fetchServerInfo(baseURL: baseURL)

            healthResponse = health
            serverInfoResponse = serverInfo
            lastCheckedAt = Date()
            connectionMessage = "Connected to \(serverInfo.application) \(serverInfo.version)."

            if trustedDeviceBundle != nil {
                await resumeTrustedSessionIfPossible(userInitiated: false)
            }
        } catch {
            healthResponse = nil
            serverInfoResponse = nil
            if let baseURL = try? apiClient.normalizedBaseURL(from: profile.baseURLString) {
                connectionMessage = apiClient.connectionMessage(for: baseURL, error: error)
            } else {
                connectionMessage = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
            }
        }
    }

    func completePairing() async {
        guard canCompletePairing else {
            pairingMessage = "Enter a pairing code and a device display name first."
            return
        }

        isCompletingPairing = true
        defer { isCompletingPairing = false }

        do {
            let baseURL = try preparedBaseURL()
            let bundle = try await apiClient.completePairing(
                pairingCode: pairingCode.trimmingCharacters(in: .whitespacesAndNewlines).uppercased(),
                displayName: pairingDisplayName.trimmingCharacters(in: .whitespacesAndNewlines),
                baseURL: baseURL
            )

            try bundleStore.save(bundle)
            trustedDeviceBundle = bundle
            pairedDevice = bundle.device
            pairingMessage = "Paired \(bundle.device.displayName). The device certificate is stored in Keychain."
            await resumeTrustedSessionIfPossible(userInitiated: true)
        } catch {
            pairingMessage = userVisibleMessage(for: error)
        }
    }

    func resumeTrustedSessionIfPossible(userInitiated: Bool) async {
        guard let bundle = trustedDeviceBundle else {
            if userInitiated {
                sessionMessage = "Pair this device first."
            }
            return
        }

        guard !isManagingTrustedSession else {
            return
        }

        let baseURL: URL
        do {
            baseURL = try preparedBaseURL()
        } catch {
            if userInitiated {
                sessionMessage = userVisibleMessage(for: error)
            }
            return
        }

        isManagingTrustedSession = true
        defer { isManagingTrustedSession = false }

        if let session = activeSession, let sessionToken = activeSessionToken {
            do {
                let refreshed = try await apiClient.refreshDeviceSession(
                    sessionID: session.id,
                    sessionToken: sessionToken,
                    baseURL: baseURL
                )
                activeSession = refreshed
                sessionMessage = "Trusted session active for \(bundle.device.displayName)."
                startHeartbeatLoop(baseURL: baseURL)
                return
            } catch {
                activeSession = nil
                activeSessionToken = nil
                heartbeatTask?.cancel()
                heartbeatTask = nil
            }
        }

        do {
            let lease = try await apiClient.openDeviceSession(
                deviceID: bundle.device.id,
                certificatePEM: bundle.certificatePEM,
                transportKind: baseURL.scheme ?? "http",
                transportAddress: nil,
                baseURL: baseURL
            )

            activeSession = lease.session
            activeSessionToken = lease.sessionToken
            sessionMessage = "Trusted session active for \(bundle.device.displayName)."
            startHeartbeatLoop(baseURL: baseURL)
        } catch {
            sessionMessage = userVisibleMessage(for: error)
        }
    }

    func disconnectTrustedSession() async {
        heartbeatTask?.cancel()
        heartbeatTask = nil

        let previousSession = activeSession
        let previousToken = activeSessionToken
        activeSession = nil
        activeSessionToken = nil

        guard let previousSession else {
            sessionMessage = trustedDeviceBundle == nil
                ? "No trusted session is active."
                : "No trusted session is active. Reconnect when you need one."
            return
        }

        do {
            let baseURL = try preparedBaseURL()
            if previousToken != nil {
                try await apiClient.closeDeviceSession(
                    sessionID: previousSession.id,
                    reason: "manual-disconnect",
                    baseURL: baseURL
                )
            }
            sessionMessage = "Trusted session closed."
        } catch {
            sessionMessage = "Trusted session closed locally. Backend close failed: \(userVisibleMessage(for: error))"
        }
    }

    func forgetPairedDevice() async {
        await disconnectTrustedSession()

        do {
            try bundleStore.clear()
            trustedDeviceBundle = nil
            pairedDevice = nil
            pairingCode = ""
            pairingMessage = "No trusted device is paired yet."
            sessionMessage = "No trusted session is active."
        } catch {
            pairingMessage = userVisibleMessage(for: error)
        }
    }

    func suspendTrustedSessionHeartbeat() {
        heartbeatTask?.cancel()
        heartbeatTask = nil
    }

    func handleAppDidBecomeActive() async {
        await resumeTrustedSessionIfPossible(userInitiated: false)
    }

    private func restoreStoredTrustedDevice() {
        do {
            let bundle = try bundleStore.load()
            trustedDeviceBundle = bundle
            pairedDevice = bundle?.device

            if let bundle {
                pairingDisplayName = bundle.device.displayName
                pairingMessage = "Paired device \(bundle.device.displayName) is stored in Keychain."
                sessionMessage = "No trusted session is active. Reconnect when needed."
            }
        } catch {
            pairingMessage = userVisibleMessage(for: error)
        }
    }

    private func preparedBaseURL() throws -> URL {
        let baseURL = try apiClient.normalizedBaseURL(from: profile.baseURLString)
        try validateConnectionTarget(baseURL)
        return baseURL
    }

    private func normalizedOptional(_ value: String) -> String? {
        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    private func validateConnectionTarget(_ baseURL: URL) throws {
        if !ApplePlatform.allowsLoopback {
            try apiClient.validateConnectionTarget(baseURL: baseURL)
        }
    }

    private func startHeartbeatLoop(baseURL: URL) {
        heartbeatTask?.cancel()

        heartbeatTask = Task { [weak self] in
            while !Task.isCancelled {
                do {
                    try await Task.sleep(nanoseconds: Self.heartbeatIntervalNanoseconds)
                } catch {
                    return
                }

                guard let self else {
                    return
                }

                await self.sendHeartbeat(baseURL: baseURL)
            }
        }
    }

    private func sendHeartbeat(baseURL: URL) async {
        guard let session = activeSession, let sessionToken = activeSessionToken else {
            heartbeatTask?.cancel()
            heartbeatTask = nil
            return
        }

        do {
            let refreshed = try await apiClient.refreshDeviceSession(
                sessionID: session.id,
                sessionToken: sessionToken,
                baseURL: baseURL
            )
            activeSession = refreshed
            if let pairedDevice {
                sessionMessage = "Trusted session active for \(pairedDevice.displayName)."
            }
        } catch {
            heartbeatTask?.cancel()
            heartbeatTask = nil
            activeSession = nil
            activeSessionToken = nil
            sessionMessage = "Trusted session heartbeat failed. Trying to reconnect..."
            await resumeTrustedSessionIfPossible(userInitiated: false)
        }
    }

    private func userVisibleMessage(for error: Error) -> String {
        if let baseURL = try? apiClient.normalizedBaseURL(from: profile.baseURLString) {
            return apiClient.connectionMessage(for: baseURL, error: error)
        }

        return (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
    }
}
