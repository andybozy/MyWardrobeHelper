import Combine
import Foundation

@MainActor
final class ConnectionViewModel: ObservableObject {
    @Published private(set) var profile: ServerProfile
    @Published var draftDisplayName: String
    @Published var draftURL: String
    @Published var draftCAFingerprint: String
    @Published private(set) var healthResponse: HealthResponse?
    @Published private(set) var serverInfoResponse: ServerInfoResponse?
    @Published private(set) var connectionMessage = "Connection test has not run yet."
    @Published private(set) var saveMessage = ""
    @Published var pairingDisplayName = ApplePlatform.deviceName
    @Published var pairingCode = ""
    @Published private(set) var pairedDevice: TrustedDeviceRecord?
    @Published private(set) var activeSession: DeviceSessionRecord?
    @Published private(set) var pairingMessage = "Enter the code issued by the server operator."
    @Published private(set) var sessionMessage = "No trusted session is active."
    @Published private(set) var isSaving = false
    @Published private(set) var isTesting = false
    @Published private(set) var isCompletingPairing = false
    @Published private(set) var isManagingTrustedSession = false
    @Published private(set) var lastCheckedAt: Date?

    private let profileStore: ServerProfileStore
    private let apiClient: APIClient
    private var configuredURL: URL?
    private var heartbeatTask: Task<Void, Never>?
    private var wantsAutomaticConnection = true
    private var isSceneActive = false

    init(profileStore: ServerProfileStore, apiClient: APIClient) {
        self.profileStore = profileStore
        self.apiClient = apiClient
        let savedProfile = profileStore.load()
        self.profile = savedProfile
        self.draftDisplayName = savedProfile.displayName
        self.draftURL = savedProfile.baseURLString
        self.draftCAFingerprint = savedProfile.caFingerprint ?? ""
    }

    convenience init() {
        self.init(profileStore: ServerProfileStore(), apiClient: APIClient())
    }

    var canTestConnection: Bool {
        canChangeProfile && !profile.baseURLString.isEmpty
    }

    var canChangeProfile: Bool {
        !isSaving && !isTesting && !isCompletingPairing && !isManagingTrustedSession
    }

    var canCompletePairing: Bool {
        canTestConnection && normalizedOptional(pairingCode) != nil && normalizedOptional(pairingDisplayName) != nil
    }

    var canReconnectTrustedSession: Bool {
        canTestConnection && pairedDevice != nil
    }

    func saveProfile() async {
        guard canChangeProfile else { return }
        isSaving = true
        defer { isSaving = false }

        var candidate = ServerProfile(displayName: normalizedOptional(draftDisplayName) ?? "Wardrobe", baseURLString: draftURL)
        candidate.caFingerprint = normalizedOptional(draftCAFingerprint)
        do {
            let origin = try apiClient.normalizedBaseURL(from: candidate.baseURLString)
            let previousOrigin = try? apiClient.normalizedBaseURL(from: profile.baseURLString)
            if origin != previousOrigin || candidate.caFingerprint != profile.caFingerprint {
                _ = try await apiClient.verifyProfile(candidate)
                try Task.checkCancellation()
            }
            let baseURL = try await apiClient.configure(candidate)
            candidate.baseURLString = baseURL.absoluteString
            if configuredURL != baseURL || candidate.caFingerprint != profile.caFingerprint {
                cancelHeartbeat()
                activeSession = nil
                pairedDevice = nil
                pairingCode = ""
                healthResponse = nil
                serverInfoResponse = nil
                lastCheckedAt = nil
                connectionMessage = "Test the saved profile to check the connection."
                pairingMessage = "Enter the code issued by the server operator."
                sessionMessage = "No trusted session is active."
                wantsAutomaticConnection = true
            }
            configuredURL = baseURL
            profile = candidate
            profileStore.save(candidate)
            draftDisplayName = candidate.displayName
            draftURL = candidate.baseURLString
            draftCAFingerprint = candidate.caFingerprint ?? ""
            saveMessage = "Saved \(candidate.displayName) at \(candidate.baseURLString)."
            await restorePairedDevice(baseURL: baseURL)
            await connectAutomatically(baseURL: baseURL)
        } catch {
            if !Task.isCancelled {
                saveMessage = userVisibleMessage(for: error)
            }
        }
    }

    func testConnection() async {
        guard canTestConnection else { return }
        isTesting = true
        defer { isTesting = false }

        do {
            let baseURL = try await prepareSavedProfile()
            lastCheckedAt = Date()
            healthResponse = nil
            serverInfoResponse = nil
            healthResponse = try await apiClient.fetchHealth(baseURL: baseURL)
            try Task.checkCancellation()
            guard pairedDevice != nil else {
                connectionMessage = "The backend is reachable. Pair this device to read wardrobe details."
                return
            }
            guard wantsAutomaticConnection else {
                connectionMessage = "The backend is reachable. Reconnect the trusted session to read wardrobe details."
                return
            }
            if activeSession == nil {
                try await openSession(baseURL: baseURL)
            }
            let info = try await apiClient.fetchServerInfo(baseURL: baseURL)
            try Task.checkCancellation()
            serverInfoResponse = info
            connectionMessage = "Connected to \(info.application) \(info.version)."
        } catch {
            if !Task.isCancelled {
                if let failure = error as? APIClientError, failure.requiresRepair || failure.canReopenLease {
                    recordSessionFailure(error)
                }
                connectionMessage = userVisibleMessage(for: error)
            }
        }
    }

    func completePairing() async {
        guard canCompletePairing else { return }
        isCompletingPairing = true
        defer { isCompletingPairing = false }

        do {
            let baseURL = try await prepareSavedProfile()
            let bundle = try await apiClient.completePairing(
                pairingCode: pairingCode.trimmingCharacters(in: .whitespacesAndNewlines).uppercased(),
                displayName: pairingDisplayName.trimmingCharacters(in: .whitespacesAndNewlines),
                baseURL: baseURL
            )
            try Task.checkCancellation()
            pairedDevice = bundle.device
            pairingCode = ""
            pairingMessage = "Paired \(bundle.device.displayName). The credential is stored in Keychain."
            wantsAutomaticConnection = true
            do {
                try await openSession(baseURL: baseURL)
            } catch {
                recordSessionFailure(error)
            }
        } catch {
            if !Task.isCancelled {
                pairingMessage = userVisibleMessage(for: error)
            }
        }
    }

    func resumeTrustedSessionIfPossible(userInitiated: Bool) async {
        guard canChangeProfile else { return }
        isManagingTrustedSession = true
        defer { isManagingTrustedSession = false }

        do {
            let baseURL = try await prepareSavedProfile()
            guard pairedDevice != nil else { return }
            if userInitiated {
                wantsAutomaticConnection = true
                let session = if activeSession == nil {
                    try await apiClient.connect(baseURL: baseURL)
                } else {
                    try await apiClient.heartbeat(baseURL: baseURL)
                }
                try updateActiveSession(session, baseURL: baseURL)
            } else {
                await connectAutomatically(baseURL: baseURL)
            }
        } catch {
            recordSessionFailure(error)
        }
    }

    func disconnectTrustedSession() async {
        guard canChangeProfile, let baseURL = configuredURL else { return }
        isManagingTrustedSession = true
        defer { isManagingTrustedSession = false }

        wantsAutomaticConnection = false
        cancelHeartbeat()
        activeSession = nil
        do {
            try await apiClient.disconnect(baseURL: baseURL)
            sessionMessage = "Trusted session closed."
        } catch {
            sessionMessage = "Session ended in this app. Server close: \(userVisibleMessage(for: error))"
        }
    }

    func forgetPairedDevice() async {
        guard canChangeProfile, let baseURL = configuredURL else { return }
        wantsAutomaticConnection = false
        cancelHeartbeat()
        activeSession = nil
        isManagingTrustedSession = true
        defer { isManagingTrustedSession = false }

        do {
            try await apiClient.forgetDevice(baseURL: baseURL)
            pairedDevice = nil
            pairingCode = ""
            pairingMessage = "Device forgotten in this app. The server operator can revoke it on the backend."
            sessionMessage = "No trusted session is active."
        } catch {
            let failure = userVisibleMessage(for: error)
            do {
                pairedDevice = try await apiClient.pairedDevice(baseURL: baseURL)
                if pairedDevice == nil {
                    pairingCode = ""
                    pairingMessage = "Device forgotten in this app. Server close: \(failure)"
                } else {
                    pairingMessage = failure
                }
            } catch {
                pairingMessage = failure
            }
        }
    }

    func updateScene(isActive: Bool) async {
        isSceneActive = isActive
        if isActive {
            await resumeTrustedSessionIfPossible(userInitiated: false)
        } else {
            cancelHeartbeat()
            if let baseURL = configuredURL {
                await apiClient.suspend(baseURL: baseURL)
            }
        }
    }

    private func prepareSavedProfile() async throws -> URL {
        let baseURL = try await apiClient.configure(profile)
        try Task.checkCancellation()
        configuredURL = baseURL
        await restorePairedDevice(baseURL: baseURL)
        try Task.checkCancellation()
        return baseURL
    }

    private func restorePairedDevice(baseURL: URL) async {
        do {
            pairedDevice = try await apiClient.pairedDevice(baseURL: baseURL)
            if let pairedDevice {
                pairingMessage = "Paired device \(pairedDevice.displayName) is stored in Keychain."
            } else if try await apiClient.requiresRepair(baseURL: baseURL) {
                pairingMessage = "This server needs a new pairing code to replace the previous credential."
            }
        } catch {
            if !Task.isCancelled {
                pairingMessage = userVisibleMessage(for: error)
            }
        }
    }

    private func connectAutomatically(baseURL: URL) async {
        guard isSceneActive, wantsAutomaticConnection, pairedDevice != nil else { return }
        do {
            try await openSession(baseURL: baseURL)
        } catch {
            recordSessionFailure(error)
        }
    }

    private func openSession(baseURL: URL) async throws {
        let session = try await apiClient.connect(baseURL: baseURL)
        try updateActiveSession(session, baseURL: baseURL)
    }

    private func updateActiveSession(_ session: DeviceSessionRecord, baseURL: URL) throws {
        try Task.checkCancellation()
        activeSession = session
        sessionMessage = "Trusted session active."
        guard isSceneActive else { return }
        cancelHeartbeat()
        heartbeatTask = Task { [weak self] in
            while !Task.isCancelled {
                do {
                    try await Task.sleep(for: .seconds(30))
                    guard let self else { return }
                    let refreshed = try await self.apiClient.heartbeat(baseURL: baseURL)
                    try Task.checkCancellation()
                    self.activeSession = refreshed
                } catch {
                    self?.recordSessionFailure(error)
                    return
                }
            }
        }
    }

    private func recordSessionFailure(_ error: Error) {
        guard !Task.isCancelled, !(error is CancellationError) else { return }
        activeSession = nil
        if (error as? APIClientError)?.requiresRepair == true {
            wantsAutomaticConnection = false
            pairingMessage = "Ask the server operator for a new pairing code."
        }
        sessionMessage = userVisibleMessage(for: error)
    }

    private func cancelHeartbeat() {
        heartbeatTask?.cancel()
        heartbeatTask = nil
    }

    private func normalizedOptional(_ value: String) -> String? {
        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    private func userVisibleMessage(for error: Error) -> String {
        if let baseURL = configuredURL {
            return apiClient.connectionMessage(for: baseURL, error: error)
        }
        return (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
    }
}
