import Foundation
import SwiftUI

enum ItemFormField: String, CaseIterable, Identifiable {
    case name
    case lifecycleState = "lifecycle_state"
    case recordedUseDates = "recorded_use_dates"
    case productionDate = "production_date"
    case acquiredOn = "acquired_on"
    case purchasePrice = "purchase_price"
    case provenanceType = "provenance_type"
    case lastCleanedOn = "last_cleaned_on"
    case lastRepairedOn = "last_repaired_on"
    case conditionLevel = "condition_level"

    var id: String { rawValue }

    var label: String {
        switch self {
        case .name:
            return "Name"
        case .lifecycleState:
            return "Lifecycle state"
        case .recordedUseDates:
            return "Recorded use dates"
        case .productionDate:
            return "Production date"
        case .acquiredOn:
            return "Acquired on"
        case .purchasePrice:
            return "Purchase price"
        case .provenanceType:
            return "Provenance type"
        case .lastCleanedOn:
            return "Last cleaned on"
        case .lastRepairedOn:
            return "Last repaired on"
        case .conditionLevel:
            return "Condition level"
        }
    }
}

struct ItemFormTextInputRow: View {
    let title: String
    @Binding var text: String
    let error: String?
    var axis: Axis = .horizontal

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            TextField(title, text: $text, axis: axis)

            if let error, !error.isEmpty {
                Label(error, systemImage: "exclamationmark.circle.fill")
                    .font(.footnote)
                    .foregroundStyle(.red)
            }
        }
    }
}

struct ItemFormDraft {
    var name: String
    var category: String
    var subcategory: String
    var brand: String
    var size: String
    var colorPrimary: String
    var colorSecondary: String
    var material: String
    var season: String
    var usageContexts: String
    var formality: String
    var status: String
    var lifecycleState: String
    var rememberedLastUsed: String
    var recordedUseDates: String
    var productionDate: String
    var acquiredOn: String
    var purchasePrice: String
    var acquisitionSource: String
    var provenanceType: String
    var careInstructions: String
    var lastCleanedOn: String
    var lastRepairedOn: String
    var needsRepair: Bool
    var conditionLevel: String
    var conditionIssues: String
    var fitNotes: String
    var alterationNotes: String
    var notes: String
}

enum ItemFormValidator {
    static let lifecycleStateOptions = [
        "active",
        "archive",
        "for-sale",
        "donate",
        "repair",
        "lent-out",
    ]

    static let provenanceTypeOptions = [
        "bought-new",
        "second-hand",
        "gifted",
        "handmade",
        "other",
    ]

    static let conditionLevelOptions = [
        "excellent",
        "good",
        "fair",
        "poor",
    ]

    static func validate(_ draft: ItemFormDraft) -> [ItemFormField: String] {
        var errors: [ItemFormField: String] = [:]

        if draft.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            errors[.name] = "Name is required."
        }

        validateChoice(
            rawValue: draft.lifecycleState,
            field: .lifecycleState,
            allowed: lifecycleStateOptions,
            errors: &errors
        )
        validateChoice(
            rawValue: draft.provenanceType,
            field: .provenanceType,
            allowed: provenanceTypeOptions,
            errors: &errors
        )
        validateChoice(
            rawValue: draft.conditionLevel,
            field: .conditionLevel,
            allowed: conditionLevelOptions,
            errors: &errors
        )

        validateDateList(rawValue: draft.recordedUseDates, field: .recordedUseDates, errors: &errors)
        validateFlexibleDate(rawValue: draft.productionDate, field: .productionDate, errors: &errors)
        validateISODate(rawValue: draft.acquiredOn, field: .acquiredOn, errors: &errors)
        validateISODate(rawValue: draft.lastCleanedOn, field: .lastCleanedOn, errors: &errors)
        validateISODate(rawValue: draft.lastRepairedOn, field: .lastRepairedOn, errors: &errors)
        validatePrice(rawValue: draft.purchasePrice, field: .purchasePrice, errors: &errors)

        return errors
    }

    static func createRequest(from draft: ItemFormDraft, original: WardrobeItem? = nil) -> CreateItemRequest {
        CreateItemRequest(
            name: draft.name,
            category: draft.category,
            subcategory: draft.subcategory,
            brand: draft.brand,
            size: draft.size,
            colorPrimary: draft.colorPrimary,
            colorSecondary: draft.colorSecondary,
            material: draft.material,
            season: draft.season,
            usageContexts: splitList(draft.usageContexts, preserving: original?.usageContexts),
            formality: draft.formality,
            status: draft.status,
            lifecycleState: draft.lifecycleState,
            currentLocationID: nil,
            rememberedLastUsed: draft.rememberedLastUsed,
            recordedUseDates: splitList(draft.recordedUseDates, preserving: original?.recordedUseDates),
            productionDate: draft.productionDate,
            acquiredOn: draft.acquiredOn,
            purchasePrice: parsePrice(draft.purchasePrice),
            acquisitionSource: draft.acquisitionSource,
            provenanceType: draft.provenanceType,
            careInstructions: draft.careInstructions,
            lastCleanedOn: draft.lastCleanedOn,
            lastRepairedOn: draft.lastRepairedOn,
            needsRepair: draft.needsRepair,
            conditionLevel: draft.conditionLevel,
            conditionIssues: splitList(draft.conditionIssues, preserving: original?.conditionIssues),
            fitNotes: draft.fitNotes,
            alterationNotes: draft.alterationNotes,
            notes: draft.notes
        )
    }

    static func fieldErrors(from error: ServerErrorBody?) -> [ItemFormField: String] {
        guard let error, error.code == "INVALID_REQUEST",
              case let .string(wireName)? = error.details?["field"],
              let field = ItemFormField(rawValue: wireName) else {
            return [:]
        }
        return [field: error.message]
    }

    static func splitList(_ rawValue: String, preserving original: [String]? = nil) -> [String] {
        if let original, rawValue == original.joined(separator: ", ") {
            return original
        }
        return rawValue
            .split(whereSeparator: { $0 == "," || $0 == "\n" })
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
    }

    static func parsePrice(_ rawValue: String) -> Double? {
        let trimmed = rawValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return nil
        }
        return Double(trimmed)
    }

    private static func validateChoice(
        rawValue: String,
        field: ItemFormField,
        allowed: [String],
        errors: inout [ItemFormField: String]
    ) {
        let trimmed = rawValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return
        }

        if !allowed.contains(trimmed.lowercased()) {
            errors[field] = "Use one of: \(allowed.joined(separator: ", "))."
        }
    }

    private static func validateDateList(
        rawValue: String,
        field: ItemFormField,
        errors: inout [ItemFormField: String]
    ) {
        let entries = splitList(rawValue)
        guard !entries.isEmpty else {
            return
        }

        if entries.contains(where: { !isISODate($0) }) {
            errors[field] = "Use comma-separated dates in YYYY-MM-DD format."
        }
    }

    private static func validateFlexibleDate(
        rawValue: String,
        field: ItemFormField,
        errors: inout [ItemFormField: String]
    ) {
        let trimmed = rawValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return
        }

        if !(isISOYear(trimmed) || isISODate(trimmed)) {
            errors[field] = "Use YYYY or YYYY-MM-DD."
        }
    }

    private static func validateISODate(
        rawValue: String,
        field: ItemFormField,
        errors: inout [ItemFormField: String]
    ) {
        let trimmed = rawValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return
        }

        if !isISODate(trimmed) {
            errors[field] = "Use YYYY-MM-DD."
        }
    }

    private static func validatePrice(
        rawValue: String,
        field: ItemFormField,
        errors: inout [ItemFormField: String]
    ) {
        let trimmed = rawValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return
        }

        guard let value = Double(trimmed) else {
            errors[field] = "Enter a numeric price such as 89.50."
            return
        }

        if !value.isFinite {
            errors[field] = "Enter a finite numeric price."
        } else if value < 0 {
            errors[field] = "Purchase price cannot be negative."
        }
    }

    private static func isISOYear(_ value: String) -> Bool {
        value.count == 4 && value.allSatisfy(\.isNumber)
    }

    private static func isISODate(_ value: String) -> Bool {
        let bytes = Array(value.utf8)
        guard bytes.count == 10 else {
            return false
        }

        return bytes[4] == 45
            && bytes[7] == 45
            && bytes.enumerated().allSatisfy { index, byte in
                index == 4 || index == 7 || (48...57).contains(byte)
            }
    }
}
