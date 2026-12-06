import Foundation

struct HealthResponse: Decodable, Equatable {
    let status: String
}

struct ServerInfoResponse: Decodable, Equatable {
    let application: String
    let version: String
    let itemCount: Int?
    let locationCount: Int?
    let tripCount: Int?

    enum CodingKeys: String, CodingKey {
        case application, version
        case itemCount = "item_count"
        case locationCount = "location_count"
        case tripCount = "trip_count"
    }
}

struct WardrobeItem: Codable, Equatable, Identifiable {
    let id: String
    let name: String
    let category: String?
    let subcategory: String?
    let brand: String?
    let size: String?
    let colorPrimary: String?
    let colorSecondary: String?
    let material: String?
    let season: String?
    let usageContexts: [String]
    let formality: String?
    let status: String?
    let lifecycleState: String?
    let currentLocationID: String?
    let rememberedLastUsed: String?
    let recordedUseDates: [String]
    let lastUsedOn: String?
    let wearCount: Int
    let productionDate: String?
    let acquiredOn: String?
    let purchasePrice: Double?
    let costPerWear: Double?
    let acquisitionSource: String?
    let provenanceType: String?
    let careInstructions: String?
    let lastCleanedOn: String?
    let lastRepairedOn: String?
    let needsRepair: Bool
    let conditionLevel: String?
    let conditionIssues: [String]
    let fitNotes: String?
    let alterationNotes: String?
    let notes: String?
    let createdAt: String
    let updatedAt: String

    enum CodingKeys: String, CodingKey {
        case id
        case name
        case category
        case subcategory
        case brand
        case size
        case colorPrimary = "color_primary"
        case colorSecondary = "color_secondary"
        case material
        case season
        case usageContexts = "usage_contexts"
        case formality
        case status
        case lifecycleState = "lifecycle_state"
        case currentLocationID = "current_location_id"
        case rememberedLastUsed = "remembered_last_used"
        case recordedUseDates = "recorded_use_dates"
        case lastUsedOn = "last_used_on"
        case wearCount = "wear_count"
        case productionDate = "production_date"
        case acquiredOn = "acquired_on"
        case purchasePrice = "purchase_price"
        case costPerWear = "cost_per_wear"
        case acquisitionSource = "acquisition_source"
        case provenanceType = "provenance_type"
        case careInstructions = "care_instructions"
        case lastCleanedOn = "last_cleaned_on"
        case lastRepairedOn = "last_repaired_on"
        case needsRepair = "needs_repair"
        case conditionLevel = "condition_level"
        case conditionIssues = "condition_issues"
        case fitNotes = "fit_notes"
        case alterationNotes = "alteration_notes"
        case notes
        case createdAt = "created_at"
        case updatedAt = "updated_at"
    }
}

struct CreateItemRequest: Codable, Equatable {
    let name: String
    let category: String?
    let subcategory: String?
    let brand: String?
    let size: String?
    let colorPrimary: String?
    let colorSecondary: String?
    let material: String?
    let season: String?
    let usageContexts: [String]
    let formality: String?
    let status: String?
    let lifecycleState: String?
    let currentLocationID: String?
    let rememberedLastUsed: String?
    let recordedUseDates: [String]
    let productionDate: String?
    let acquiredOn: String?
    let purchasePrice: Double?
    let acquisitionSource: String?
    let provenanceType: String?
    let careInstructions: String?
    let lastCleanedOn: String?
    let lastRepairedOn: String?
    let needsRepair: Bool
    let conditionLevel: String?
    let conditionIssues: [String]
    let fitNotes: String?
    let alterationNotes: String?
    let notes: String?

    enum CodingKeys: String, CodingKey, CaseIterable {
        case name
        case category
        case subcategory
        case brand
        case size
        case colorPrimary = "color_primary"
        case colorSecondary = "color_secondary"
        case material
        case season
        case usageContexts = "usage_contexts"
        case formality
        case status
        case lifecycleState = "lifecycle_state"
        case currentLocationID = "current_location_id"
        case rememberedLastUsed = "remembered_last_used"
        case recordedUseDates = "recorded_use_dates"
        case productionDate = "production_date"
        case acquiredOn = "acquired_on"
        case purchasePrice = "purchase_price"
        case acquisitionSource = "acquisition_source"
        case provenanceType = "provenance_type"
        case careInstructions = "care_instructions"
        case lastCleanedOn = "last_cleaned_on"
        case lastRepairedOn = "last_repaired_on"
        case needsRepair = "needs_repair"
        case conditionLevel = "condition_level"
        case conditionIssues = "condition_issues"
        case fitNotes = "fit_notes"
        case alterationNotes = "alteration_notes"
        case notes
    }
}

struct ItemPatchRequest: Encodable {
    let changes: [String: JSONValue]

    init(original: WardrobeItem, edited: CreateItemRequest) throws {
        let encoder = JSONEncoder()
        let decoder = JSONDecoder()
        let previous = try decoder.decode([String: JSONValue].self, from: encoder.encode(original))
        let updated = try decoder.decode([String: JSONValue].self, from: encoder.encode(edited))
        var changes: [String: JSONValue] = [:]
        for field in CreateItemRequest.CodingKeys.allCases where field != .currentLocationID {
            let key = field.rawValue
            let value = updated[key] ?? .null
            if value != (previous[key] ?? .null) {
                changes[key] = value
            }
        }
        self.changes = changes
    }

    func encode(to encoder: Encoder) throws {
        try changes.encode(to: encoder)
    }
}

struct ItemsListResponse: Decodable, Equatable {
    let items: [WardrobeItem]
}

struct ServerErrorEnvelope: Decodable, Equatable {
    let error: ServerErrorBody
}

struct ServerErrorBody: Decodable, Equatable {
    let code: String
    let message: String
    let details: [String: JSONValue]?
    var requestID: String?

    enum CodingKeys: String, CodingKey {
        case code, message, details
        case requestID = "request_id"
    }
}

enum JSONValue: Codable, Equatable {
    case null, boolean(Bool), integer(Int64), number(Double), string(String)
    case array([JSONValue]), object([String: JSONValue])

    init(from decoder: Decoder) throws {
        let value = try decoder.singleValueContainer()
        if value.decodeNil() { self = .null }
        else if let flag = try? value.decode(Bool.self) { self = .boolean(flag) }
        else if let integer = try? value.decode(Int64.self) { self = .integer(integer) }
        else if let number = try? value.decode(Double.self) { self = .number(number) }
        else if let string = try? value.decode(String.self) { self = .string(string) }
        else if let array = try? value.decode([JSONValue].self) { self = .array(array) }
        else { self = .object(try value.decode([String: JSONValue].self)) }
    }

    func encode(to encoder: Encoder) throws {
        var value = encoder.singleValueContainer()
        switch self {
        case .null: try value.encodeNil()
        case let .boolean(flag): try value.encode(flag)
        case let .integer(integer): try value.encode(integer)
        case let .number(number): try value.encode(number)
        case let .string(string): try value.encode(string)
        case let .array(array): try value.encode(array)
        case let .object(object): try value.encode(object)
        }
    }
}

struct ItemMediaRecord: Codable, Equatable, Identifiable {
    let id: String
    let itemID: String
    let mediaKind: String
    let relativeFilePath: String
    let originalFilename: String
    let mimeType: String
    let fileSizeBytes: Int
    let durationMS: Int?
    let width: Int?
    let height: Int?
    let caption: String?
    let sortOrder: Int
    let createdAt: String

    enum CodingKeys: String, CodingKey {
        case id
        case itemID = "item_id"
        case mediaKind = "media_kind"
        case relativeFilePath = "relative_file_path"
        case originalFilename = "original_filename"
        case mimeType = "mime_type"
        case fileSizeBytes = "file_size_bytes"
        case durationMS = "duration_ms"
        case width
        case height
        case caption
        case sortOrder = "sort_order"
        case createdAt = "created_at"
    }
}

struct ItemMediaListResponse: Decodable, Equatable {
    let media: [ItemMediaRecord]
}

struct ItemPhotoAnalysisSuggestion: Codable, Equatable {
    let name: String?
    let category: String?
    let subcategory: String?
    let brand: String?
    let size: String?
    let colorPrimary: String?
    let colorSecondary: String?
    let material: String?
    let season: String?
    let usageContexts: [String]
    let formality: String?
    let status: String?
    let lifecycleState: String?
    let rememberedLastUsed: String?
    let recordedUseDates: [String]
    let productionDate: String?
    let acquiredOn: String?
    let purchasePrice: Double?
    let acquisitionSource: String?
    let provenanceType: String?
    let careInstructions: String?
    let lastCleanedOn: String?
    let lastRepairedOn: String?
    let needsRepair: Bool?
    let conditionLevel: String?
    let conditionIssues: [String]
    let fitNotes: String?
    let alterationNotes: String?
    let notes: String?
    let summary: String
    let warnings: [String]

    enum CodingKeys: String, CodingKey {
        case name
        case category
        case subcategory
        case brand
        case size
        case colorPrimary = "color_primary"
        case colorSecondary = "color_secondary"
        case material
        case season
        case usageContexts = "usage_contexts"
        case formality
        case status
        case lifecycleState = "lifecycle_state"
        case rememberedLastUsed = "remembered_last_used"
        case recordedUseDates = "recorded_use_dates"
        case productionDate = "production_date"
        case acquiredOn = "acquired_on"
        case purchasePrice = "purchase_price"
        case acquisitionSource = "acquisition_source"
        case provenanceType = "provenance_type"
        case careInstructions = "care_instructions"
        case lastCleanedOn = "last_cleaned_on"
        case lastRepairedOn = "last_repaired_on"
        case needsRepair = "needs_repair"
        case conditionLevel = "condition_level"
        case conditionIssues = "condition_issues"
        case fitNotes = "fit_notes"
        case alterationNotes = "alteration_notes"
        case notes
        case summary
        case warnings
    }
}

extension ItemPhotoAnalysisSuggestion {
    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        self.init(
            name: try values.decodeIfPresent(String.self, forKey: .name),
            category: try values.decodeIfPresent(String.self, forKey: .category),
            subcategory: try values.decodeIfPresent(String.self, forKey: .subcategory),
            brand: try values.decodeIfPresent(String.self, forKey: .brand),
            size: try values.decodeIfPresent(String.self, forKey: .size),
            colorPrimary: try values.decodeIfPresent(String.self, forKey: .colorPrimary),
            colorSecondary: try values.decodeIfPresent(String.self, forKey: .colorSecondary),
            material: try values.decodeIfPresent(String.self, forKey: .material),
            season: try values.decodeIfPresent(String.self, forKey: .season),
            usageContexts: try values.decodeIfPresent([String].self, forKey: .usageContexts) ?? [],
            formality: try values.decodeIfPresent(String.self, forKey: .formality),
            status: try values.decodeIfPresent(String.self, forKey: .status),
            lifecycleState: try values.decodeIfPresent(String.self, forKey: .lifecycleState),
            rememberedLastUsed: try values.decodeIfPresent(String.self, forKey: .rememberedLastUsed),
            recordedUseDates: try values.decodeIfPresent([String].self, forKey: .recordedUseDates) ?? [],
            productionDate: try values.decodeIfPresent(String.self, forKey: .productionDate),
            acquiredOn: try values.decodeIfPresent(String.self, forKey: .acquiredOn),
            purchasePrice: try values.decodeIfPresent(Double.self, forKey: .purchasePrice),
            acquisitionSource: try values.decodeIfPresent(String.self, forKey: .acquisitionSource),
            provenanceType: try values.decodeIfPresent(String.self, forKey: .provenanceType),
            careInstructions: try values.decodeIfPresent(String.self, forKey: .careInstructions),
            lastCleanedOn: try values.decodeIfPresent(String.self, forKey: .lastCleanedOn),
            lastRepairedOn: try values.decodeIfPresent(String.self, forKey: .lastRepairedOn),
            needsRepair: try values.decodeIfPresent(Bool.self, forKey: .needsRepair),
            conditionLevel: try values.decodeIfPresent(String.self, forKey: .conditionLevel),
            conditionIssues: try values.decodeIfPresent([String].self, forKey: .conditionIssues) ?? [],
            fitNotes: try values.decodeIfPresent(String.self, forKey: .fitNotes),
            alterationNotes: try values.decodeIfPresent(String.self, forKey: .alterationNotes),
            notes: try values.decodeIfPresent(String.self, forKey: .notes),
            summary: try values.decode(String.self, forKey: .summary),
            warnings: try values.decodeIfPresent([String].self, forKey: .warnings) ?? []
        )
    }
}

struct ItemPhotoAnalysisResponse: Decodable, Equatable {
    let suggestion: ItemPhotoAnalysisSuggestion
}

struct ItemSuggestionBootstrapResponse: Decodable, Equatable {
    let format: String
    let prompt: String
}

struct ImportItemSuggestionRequest: Encodable, Equatable {
    let content: String
}

struct PairingApprovalResponse: Decodable, Equatable {
    let id: String
    let pairingCode: String
    let requestedDeviceName: String?
    let status: String
    let expiresAt: String
    let consumedAt: String?
    let createdAt: String

    enum CodingKeys: String, CodingKey {
        case id
        case pairingCode = "pairing_code"
        case requestedDeviceName = "requested_device_name"
        case status
        case expiresAt = "expires_at"
        case consumedAt = "consumed_at"
        case createdAt = "created_at"
    }
}

struct CreatePairingApprovalRequest: Encodable, Equatable {
    let requestedDeviceName: String?

    enum CodingKeys: String, CodingKey {
        case requestedDeviceName = "requested_device_name"
    }
}

struct CompletePairingRequest: Encodable, Equatable {
    let pairingCode: String
    let displayName: String

    enum CodingKeys: String, CodingKey {
        case pairingCode = "pairing_code"
        case displayName = "display_name"
    }
}

struct TrustedDeviceRecord: Codable, Equatable, Identifiable {
    let id: String
    let displayName: String
    let certificatePEM: String
    let certificateFingerprintSHA256: String
    let status: String
    let pairedAt: String
    let lastSeenAt: String?
    let revokedAt: String?
    let notes: String?

    enum CodingKeys: String, CodingKey {
        case id
        case displayName = "display_name"
        case certificatePEM = "certificate_pem"
        case certificateFingerprintSHA256 = "certificate_fingerprint_sha256"
        case status
        case pairedAt = "paired_at"
        case lastSeenAt = "last_seen_at"
        case revokedAt = "revoked_at"
        case notes
    }
}

struct TrustedDeviceBundleResponse: Codable, Equatable {
    let device: TrustedDeviceRecord
    let certificatePEM: String
    let privateKeyPEM: String
    let caCertificatePEM: String

    enum CodingKeys: String, CodingKey {
        case device
        case certificatePEM = "certificate_pem"
        case privateKeyPEM = "private_key_pem"
        case caCertificatePEM = "ca_certificate_pem"
    }
}

struct SessionChallengeRequest: Codable, Equatable {
    let deviceID: String
    enum CodingKeys: String, CodingKey { case deviceID = "device_id" }
}

struct SessionChallengeResponse: Codable, Equatable {
    let challenge: String
    let expiresInSeconds: Int
    enum CodingKeys: String, CodingKey {
        case challenge
        case expiresInSeconds = "expires_in_seconds"
    }
}

struct OpenDeviceSessionRequest: Codable, Equatable {
    let deviceID: String
    let challenge: String
    let signatureDERHex: String
    let transportKind: String
    let transportAddress: String?

    enum CodingKeys: String, CodingKey {
        case deviceID = "device_id"
        case challenge
        case signatureDERHex = "signature_der_hex"
        case transportKind = "transport_kind"
        case transportAddress = "transport_address"
    }
}

struct LegacyOpenDeviceSessionRequest: Encodable, Equatable {
    let deviceID: String
    let certificatePEM: String
    let transportKind: String
    let transportAddress: String?

    enum CodingKeys: String, CodingKey {
        case deviceID = "device_id"
        case certificatePEM = "certificate_pem"
        case transportKind = "transport_kind"
        case transportAddress = "transport_address"
    }
}

struct DeviceSessionRecord: Codable, Equatable, Identifiable {
    let id: String
    let deviceID: String
    let status: String
    let transportKind: String
    let transportAddress: String?
    let startedAt: String
    let lastHeartbeatAt: String
    let expiresAt: String
    let endedAt: String?
    let endReason: String?

    enum CodingKeys: String, CodingKey {
        case id
        case deviceID = "device_id"
        case status
        case transportKind = "transport_kind"
        case transportAddress = "transport_address"
        case startedAt = "started_at"
        case lastHeartbeatAt = "last_heartbeat_at"
        case expiresAt = "expires_at"
        case endedAt = "ended_at"
        case endReason = "end_reason"
    }
}

struct DeviceSessionLeaseResponse: Decodable, Equatable {
    let session: DeviceSessionRecord
    let sessionToken: String

    enum CodingKeys: String, CodingKey {
        case session
        case sessionToken = "session_token"
    }
}

struct RefreshDeviceSessionRequest: Codable, Equatable {
    init() {}

    init(from decoder: Decoder) throws {
        let values = try decoder.singleValueContainer()
        guard try values.decode([String: JSONValue].self).isEmpty else {
            throw DecodingError.dataCorruptedError(in: values, debugDescription: "Expected an empty heartbeat body")
        }
    }
}

struct LegacyRefreshDeviceSessionRequest: Encodable, Equatable {
    let sessionToken: String

    enum CodingKeys: String, CodingKey {
        case sessionToken = "session_token"
    }
}

struct CloseDeviceSessionRequest: Encodable, Equatable {
    let reason: String
}

struct PhysicalTagRecord: Codable, Equatable, Identifiable {
    let id: String
    let tagType: String
    let externalIdentifier: String
    let label: String?
    let boundEntityType: String
    let boundEntityID: String
    let notes: String?
    let createdAt: String
    let updatedAt: String

    enum CodingKeys: String, CodingKey {
        case id
        case tagType = "tag_type"
        case externalIdentifier = "external_identifier"
        case label
        case boundEntityType = "bound_entity_type"
        case boundEntityID = "bound_entity_id"
        case notes
        case createdAt = "created_at"
        case updatedAt = "updated_at"
    }
}

struct ResolvePhysicalTagRequest: Encodable, Equatable {
    let tagType: String
    let externalIdentifier: String

    enum CodingKeys: String, CodingKey {
        case tagType = "tag_type"
        case externalIdentifier = "external_identifier"
    }
}

struct ResolvedPhysicalTagResponse: Decodable, Equatable {
    let tag: PhysicalTagRecord
    let entityName: String?

    enum CodingKeys: String, CodingKey {
        case tag
        case entityName = "entity_name"
    }
}
