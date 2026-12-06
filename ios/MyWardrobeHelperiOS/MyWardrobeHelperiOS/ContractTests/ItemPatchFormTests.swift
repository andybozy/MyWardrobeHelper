import Foundation
import XCTest

final class ItemPatchFormTests: XCTestCase {
    func testBlankFieldsClearExistingValuesAndOmitUntouchedMissingValues() throws {
        let saved = try item(["notes": "Original note", "purchase_price": 24.5])
        var form = draft(from: saved)
        XCTAssertEqual(try body(form, original: saved), [:])

        form.notes = " \n  "
        form.purchasePrice = ""
        XCTAssertTrue(ItemFormValidator.validate(form, original: saved).isEmpty)
        XCTAssertEqual(try body(form, original: saved), ["notes": .null, "purchase_price": .null])
    }

    func testUnchangedCommaEntriesSurviveAndAnEmptiedListIsAnArray() throws {
        let saved = try item([
            "condition_issues": ["hem, left", "lining"],
            "usage_contexts": ["winter", "outdoors, evenings"],
            "recorded_use_dates": ["2026-03-01"],
        ])
        var form = draft(from: saved)
        form.usageContexts = ""
        form.recordedUseDates = "2026-03-01, 2026-03-04"
        XCTAssertTrue(ItemFormValidator.validate(form, original: saved).isEmpty)
        XCTAssertEqual(try body(form, original: saved), [
            "usage_contexts": .array([]),
            "recorded_use_dates": .array([.string("2026-03-01"), .string("2026-03-04")]),
        ])
    }

    func testSeasonCanChangeOrClearWithoutMovingTheItem() throws {
        let saved = try item([
            "season": "winter", "usage_contexts": ["winter", "work"],
            "current_location_id": "original-location",
        ])
        var form = draft(from: saved)
        form.season = "spring"
        XCTAssertEqual(try body(form, original: saved), ["season": .string("spring")])

        form.season = ""
        XCTAssertEqual(try body(form, original: saved), ["season": .null])

        form.usageContexts = "work"
        let encoder = JSONEncoder()
        let decoder = JSONDecoder()
        let changes = ItemFormValidator.createRequest(from: form, original: saved)
        var edited = try decoder.decode([String: JSONValue].self, from: encoder.encode(changes))
        edited["current_location_id"] = .string("different-location")
        let withDifferentLocation = try decoder.decode(CreateItemRequest.self, from: encoder.encode(edited))
        let patch = try ItemPatchRequest(original: saved, edited: withDifferentLocation)
        XCTAssertEqual(try decoder.decode([String: JSONValue].self, from: encoder.encode(patch)), [
            "season": .null, "usage_contexts": .array([.string("work")]),
        ])
    }

    func testUnrelatedEditPreservesLegacyValues() throws {
        let saved = try item([
            "category": "", "brand": " Legacy name ", "recorded_use_dates": ["legacy date"],
            "usage_contexts": ["", " work ", "evenings, anywhere"],
            "lifecycle_state": "old inventory status", "condition_level": "previous condition scale",
            "production_date": "sometime last century", "acquired_on": "2018-02-31",
            "purchase_price": -12.0, "notes": "Original",
        ])
        var form = draft(from: saved)
        form.notes = "Revised"
        XCTAssertTrue(ItemFormValidator.validate(form, original: saved).isEmpty)
        XCTAssertEqual(try body(form, original: saved), ["notes": .string("Revised")])

        form.lifecycleState = "still invalid"
        XCTAssertNotNil(ItemFormValidator.validate(form, original: saved)[.lifecycleState])
        form.lifecycleState = "active"
        XCTAssertTrue(ItemFormValidator.validate(form, original: saved).isEmpty)
        XCTAssertEqual(try body(form, original: saved), [
            "notes": .string("Revised"), "lifecycle_state": .string("active"),
        ])
    }

    private func body(_ form: ItemFormDraft, original: WardrobeItem) throws -> [String: JSONValue] {
        let patch = try ItemFormValidator.patchRequest(from: form, original: original)
        return try JSONDecoder().decode([String: JSONValue].self, from: JSONEncoder().encode(patch))
    }

    private func item(_ fields: [String: Any]) throws -> WardrobeItem {
        let base: [String: Any] = [
            "id": "test-item", "name": "Fixture item", "usage_contexts": [], "recorded_use_dates": [],
            "needs_repair": false, "condition_issues": [], "wear_count": 0,
            "created_at": "2024-01-03 00:00:00", "updated_at": "2024-01-03 00:00:00",
        ]
        let data = try JSONSerialization.data(withJSONObject: base.merging(fields) { _, field in field })
        return try JSONDecoder().decode(WardrobeItem.self, from: data)
    }

    private func draft(from item: WardrobeItem) -> ItemFormDraft {
        ItemFormDraft(
            name: item.name, category: item.category ?? "", subcategory: item.subcategory ?? "",
            brand: item.brand ?? "", size: item.size ?? "", colorPrimary: item.colorPrimary ?? "",
            colorSecondary: item.colorSecondary ?? "", material: item.material ?? "", season: item.season ?? "",
            usageContexts: item.usageContexts.joined(separator: ", "), formality: item.formality ?? "",
            status: item.status ?? "", lifecycleState: item.lifecycleState ?? "",
            rememberedLastUsed: item.rememberedLastUsed ?? "", recordedUseDates: item.recordedUseDates.joined(separator: ", "),
            productionDate: item.productionDate ?? "", acquiredOn: item.acquiredOn ?? "",
            purchasePrice: item.purchasePrice.map { String($0) } ?? "", acquisitionSource: item.acquisitionSource ?? "",
            provenanceType: item.provenanceType ?? "", careInstructions: item.careInstructions ?? "",
            lastCleanedOn: item.lastCleanedOn ?? "", lastRepairedOn: item.lastRepairedOn ?? "",
            needsRepair: item.needsRepair, conditionLevel: item.conditionLevel ?? "",
            conditionIssues: item.conditionIssues.joined(separator: ", "), fitNotes: item.fitNotes ?? "",
            alterationNotes: item.alterationNotes ?? "", notes: item.notes ?? ""
        )
    }
}
