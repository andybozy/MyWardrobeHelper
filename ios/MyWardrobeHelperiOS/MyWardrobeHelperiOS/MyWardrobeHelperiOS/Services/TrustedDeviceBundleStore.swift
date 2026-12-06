import Foundation
import Security

enum TrustedDeviceBundleStoreError: LocalizedError {
    case loadFailed(OSStatus)
    case saveFailed(OSStatus)
    case deleteFailed(OSStatus)
    case verificationFailed

    var errorDescription: String? {
        switch self {
        case .loadFailed: return "The paired device could not be read from Keychain."
        case .saveFailed: return "The paired device could not be saved to Keychain."
        case .deleteFailed: return "The paired device could not be removed from Keychain."
        case .verificationFailed: return "The saved device credential could not be verified."
        }
    }
}

@MainActor
protocol DeviceCredentialStorage {
    func contains(account: String) throws -> Bool
    func read(account: String) throws -> Data?
    func write(_ data: Data, account: String) throws
    func remove(account: String) throws
}

@MainActor
final class TrustedDeviceBundleStore {
    private static let legacyAccount = "default-paired-device"
    private let storage: any DeviceCredentialStorage

    init(storage: any DeviceCredentialStorage) {
        self.storage = storage
    }

    convenience init() {
        self.init(storage: SystemDeviceCredentialStorage())
    }

    func hasLegacyCredential() throws -> Bool {
        try storage.contains(account: Self.legacyAccount)
    }

    func load(scope: ServerConnection) throws -> TrustedDeviceBundleResponse? {
        guard let data = try storage.read(account: scope.keychainAccount) else { return nil }
        return try JSONDecoder().decode(TrustedDeviceBundleResponse.self, from: data)
    }

    func save(_ bundle: TrustedDeviceBundleResponse, scope: ServerConnection) throws {
        try storage.write(JSONEncoder().encode(bundle), account: scope.keychainAccount)
        guard try load(scope: scope) == bundle else {
            throw TrustedDeviceBundleStoreError.verificationFailed
        }
        // The unbound legacy record can no longer be used to connect to any server.
        try? storage.remove(account: Self.legacyAccount)
    }

    func clear(scope: ServerConnection) throws {
        try storage.remove(account: scope.keychainAccount)
    }
}

@MainActor
struct SystemDeviceCredentialStorage: DeviceCredentialStorage {
    private let service = "com.andybozy.MyWardrobeHelperiOS.trusted-device"

    func contains(account: String) throws -> Bool {
        var query = baseQuery(account: account)
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        switch SecItemCopyMatching(query as CFDictionary, nil) {
        case errSecSuccess: return true
        case errSecItemNotFound: return false
        case let status: throw TrustedDeviceBundleStoreError.loadFailed(status)
        }
    }

    func read(account: String) throws -> Data? {
        var query = baseQuery(account: account)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne

        var item: CFTypeRef?
        switch SecItemCopyMatching(query as CFDictionary, &item) {
        case errSecSuccess:
            guard let data = item as? Data else {
                throw TrustedDeviceBundleStoreError.verificationFailed
            }
            return data
        case errSecItemNotFound:
            return nil
        case let status:
            throw TrustedDeviceBundleStoreError.loadFailed(status)
        }
    }

    func write(_ data: Data, account: String) throws {
        let query = baseQuery(account: account)
        let attributes = [kSecValueData as String: data]
        switch SecItemUpdate(query as CFDictionary, attributes as CFDictionary) {
        case errSecSuccess:
            return
        case errSecItemNotFound:
            var createQuery = query
            createQuery[kSecValueData as String] = data
            createQuery[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
            let status = SecItemAdd(createQuery as CFDictionary, nil)
            guard status == errSecSuccess else {
                throw TrustedDeviceBundleStoreError.saveFailed(status)
            }
        case let status:
            throw TrustedDeviceBundleStoreError.saveFailed(status)
        }
    }

    func remove(account: String) throws {
        let status = SecItemDelete(baseQuery(account: account) as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else {
            throw TrustedDeviceBundleStoreError.deleteFailed(status)
        }
    }

    private func baseQuery(account: String) -> [String: Any] {
        var query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
        #if os(macOS)
        if account != "default-paired-device" {
            query[kSecUseDataProtectionKeychain as String] = true
        }
        #endif
        return query
    }
}
