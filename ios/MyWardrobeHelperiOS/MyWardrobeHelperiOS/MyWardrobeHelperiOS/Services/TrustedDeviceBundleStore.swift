import Foundation
import Security

enum TrustedDeviceBundleStoreError: LocalizedError {
    case saveFailed(OSStatus)
    case loadFailed(OSStatus)
    case deleteFailed(OSStatus)
    case decodeFailed

    var errorDescription: String? {
        switch self {
        case let .saveFailed(status):
            return "Could not save the paired-device bundle in Keychain (\(status))."
        case let .loadFailed(status):
            return "Could not load the paired-device bundle from Keychain (\(status))."
        case let .deleteFailed(status):
            return "Could not delete the paired-device bundle from Keychain (\(status))."
        case .decodeFailed:
            return "The stored paired-device bundle could not be decoded."
        }
    }
}

final class TrustedDeviceBundleStore {
    private let service = "com.andybozy.MyWardrobeHelperiOS.trusted-device"
    private let account = "default-paired-device"

    func load() throws -> TrustedDeviceBundleResponse? {
        var query = baseQuery()
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne

        var item: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &item)
        switch status {
        case errSecSuccess:
            guard let data = item as? Data else {
                throw TrustedDeviceBundleStoreError.decodeFailed
            }
            guard let bundle = try? JSONDecoder().decode(TrustedDeviceBundleResponse.self, from: data) else {
                throw TrustedDeviceBundleStoreError.decodeFailed
            }
            return bundle
        case errSecItemNotFound:
            return nil
        default:
            throw TrustedDeviceBundleStoreError.loadFailed(status)
        }
    }

    func save(_ bundle: TrustedDeviceBundleResponse) throws {
        let data = try JSONEncoder().encode(bundle)
        let query = baseQuery()
        let attributes = [kSecValueData as String: data]

        let updateStatus = SecItemUpdate(query as CFDictionary, attributes as CFDictionary)
        switch updateStatus {
        case errSecSuccess:
            return
        case errSecItemNotFound:
            var createQuery = query
            createQuery[kSecValueData as String] = data
            let createStatus = SecItemAdd(createQuery as CFDictionary, nil)
            guard createStatus == errSecSuccess else {
                throw TrustedDeviceBundleStoreError.saveFailed(createStatus)
            }
        default:
            throw TrustedDeviceBundleStoreError.saveFailed(updateStatus)
        }
    }

    func clear() throws {
        let status = SecItemDelete(baseQuery() as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else {
            throw TrustedDeviceBundleStoreError.deleteFailed(status)
        }
    }

    private func baseQuery() -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
    }
}
