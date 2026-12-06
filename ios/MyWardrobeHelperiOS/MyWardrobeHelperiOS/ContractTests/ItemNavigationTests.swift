import Foundation
import XCTest

@MainActor
private final class HeldItemRead<Value: Sendable> {
    let started = XCTestExpectation(description: "started a delayed fixture response")
    private var continuation: CheckedContinuation<Value, Error>?
    private(set) var observedCancellation = false

    func read() async throws -> Value {
        defer { observedCancellation = Task.isCancelled }
        return try await withCheckedThrowingContinuation { continuation in
            self.continuation = continuation
            started.fulfill()
        }
    }

    func resolve(_ result: Result<Value, Error>) {
        if let continuation {
            self.continuation = nil
            continuation.resume(with: result)
        } else {
            XCTFail("No pending fixture request to resolve")
        }
    }
}

private enum ItemFixtureError: Error { case unexpectedRequest }

@MainActor
private final class FixtureItemAPI: ItemAPI {
    var lists: [@MainActor () async throws -> [WardrobeItem]] = []
    var items: [@MainActor () async throws -> WardrobeItem] = []
    var media: [@MainActor () async throws -> [ItemMediaRecord]] = []
    var create: (@MainActor () async throws -> WardrobeItem)?
    var update: (@MainActor () async throws -> WardrobeItem)?
    private(set) var updatePatch: [String: JSONValue]?
    private(set) var deletedItemIDs: [String] = []

    func normalizedBaseURL(from rawValue: String) throws -> URL {
        try ServerOrigin(rawValue).url
    }

    func fetchItems(baseURL: URL) async throws -> [WardrobeItem] {
        guard !lists.isEmpty else { throw ItemFixtureError.unexpectedRequest }
        let next = lists.removeFirst()
        return try await next()
    }

    func fetchItem(id: String, baseURL: URL) async throws -> WardrobeItem {
        guard !items.isEmpty else { throw ItemFixtureError.unexpectedRequest }
        let next = items.removeFirst()
        return try await next()
    }

    func createItem(_ requestBody: CreateItemRequest, baseURL: URL) async throws -> WardrobeItem {
        guard let create else { throw ItemFixtureError.unexpectedRequest }
        return try await create()
    }

    func updateItem(id: String, requestBody: ItemPatchRequest, baseURL: URL) async throws -> WardrobeItem {
        guard let update else { throw ItemFixtureError.unexpectedRequest }
        updatePatch = requestBody.changes
        return try await update()
    }

    func deleteItem(id: String, baseURL: URL) async throws { deletedItemIDs.append(id) }

    func fetchItemMedia(itemID: String, baseURL: URL) async throws -> [ItemMediaRecord] {
        guard !media.isEmpty else { throw ItemFixtureError.unexpectedRequest }
        let next = media.removeFirst()
        return try await next()
    }

    func deleteItemMedia(itemID: String, mediaID: String, baseURL: URL) async throws {
        throw ItemFixtureError.unexpectedRequest
    }

    func analyzeItemPhoto(_ upload: PendingMediaUpload, baseURL: URL) async throws -> ItemPhotoAnalysisSuggestion {
        throw ItemFixtureError.unexpectedRequest
    }

    func fetchItemSuggestionBootstrap(baseURL: URL) async throws -> ItemSuggestionBootstrapResponse {
        throw ItemFixtureError.unexpectedRequest
    }

    func importItemSuggestion(content: String, baseURL: URL) async throws -> ItemPhotoAnalysisSuggestion {
        throw ItemFixtureError.unexpectedRequest
    }
}

final class ItemNavigationTests: XCTestCase {
    @MainActor private let origin = "https://fixture.invalid"

    @MainActor
    func testCreateEditDeleteReflectBackendResponsesAndInvalidateOldListRead() async throws {
        let api = FixtureItemAPI()
        let server = ItemServerScope(baseURLString: origin, fingerprint: nil)
        let list = ItemsViewModel(apiClient: api)
        list.selectServer(server)
        let initial = try item(id: "initial", name: "Original")
        api.lists = [{ [initial] }]
        await list.loadItems(server: server)

        let staleList = HeldItemRead<[WardrobeItem]>()
        api.lists = [staleList.read]
        let previousLoad = Task { await list.loadItems(server: server) }
        await fulfillment(of: [staleList.started], timeout: 2)

        let created = try item(id: "new", name: "Server created")
        api.create = { created }
        let didCreate = await list.createItem(
            requestBody: ItemFormValidator.createRequest(from: draft(name: "New item")), server: server
        )
        XCTAssertTrue(didCreate)
        staleList.resolve(.success([initial]))
        await previousLoad.value
        XCTAssertTrue(staleList.observedCancellation)
        XCTAssertEqual(list.items, [initial, created])

        let target = ItemDetailScope(server: server, itemID: created.id)
        let detail = detailViewModel(api)
        api.items = [{ created }]
        api.media = [{ [] }]
        await detail.loadItem(target)

        let revised = try item(id: created.id, name: "Server revised")
        api.update = { revised }
        let written = await detail.updateItem(original: created, draft: draft(name: "Edit request"), target: target)
        list.recordItem(try XCTUnwrap(written), server: server)
        XCTAssertEqual(api.updatePatch, ["name": .string("Edit request")])
        XCTAssertEqual(detail.item, revised)
        XCTAssertEqual(list.items, [initial, revised])

        let didDelete = await detail.deleteItem(target)
        XCTAssertTrue(didDelete)
        list.removeItem(target.itemID, server: server)
        XCTAssertEqual(api.deletedItemIDs, [created.id])
        XCTAssertNil(detail.item)
        XCTAssertEqual(list.items, [initial])
    }

    @MainActor
    func testItemAppearsBeforeMediaAndRemainsVisibleThroughMediaFailureAndRetry() async throws {
        let api = FixtureItemAPI()
        let entry = try item(id: "example", name: "Fixture coat")
        let attachment = try media(id: "photo", itemID: entry.id)
        let target = ItemDetailScope(server: ItemServerScope(baseURLString: origin, fingerprint: nil), itemID: entry.id)
        let held = HeldItemRead<[ItemMediaRecord]>()
        api.items = [{ entry }]
        api.media = [held.read, { [attachment] }]
        let detail = detailViewModel(api)
        let load = Task { await detail.loadItem(target) }

        await fulfillment(of: [held.started], timeout: 2)
        XCTAssertEqual(detail.item, entry)
        XCTAssertFalse(detail.isLoading)
        XCTAssertTrue(detail.isLoadingMedia)
        let failure = APIClientError.server(status: 503, body: ServerErrorBody(
            code: "MEDIA_UNAVAILABLE", message: "Media temporarily unavailable.", details: nil, requestID: nil
        ))
        held.resolve(.failure(failure))
        await load.value
        XCTAssertEqual(detail.item, entry)
        XCTAssertNil(detail.itemLoadError)
        XCTAssertEqual(detail.mediaLoadError, "Media temporarily unavailable.")
        XCTAssertFalse(detail.isLoadingMedia)

        await detail.loadMedia(target)
        XCTAssertEqual(detail.item, entry)
        XCTAssertEqual(detail.media, [attachment])
        XCTAssertNil(detail.mediaLoadError)
    }

    @MainActor
    func testRapidListRefreshAndPinChangeIgnoreLateDataAndLateFailure() async throws {
        let api = FixtureItemAPI()
        let before = ItemServerScope(baseURLString: origin, fingerprint: "old-pin")
        let after = ItemServerScope(baseURLString: origin, fingerprint: "new-pin")
        let vm = ItemsViewModel(apiClient: api)
        vm.selectServer(before)
        let lateRefresh = HeldItemRead<[WardrobeItem]>()
        let lateProfile = HeldItemRead<[WardrobeItem]>()
        let oldData = try item(id: "old", name: "Old")
        let newData = try item(id: "new", name: "New")
        let current = try item(id: "current", name: "Current")
        api.lists = [lateRefresh.read, { [newData] }, lateProfile.read, { [current] }]

        let first = Task { await vm.loadItems(server: before) }
        await fulfillment(of: [lateRefresh.started], timeout: 2)
        await vm.loadItems(server: before)
        lateRefresh.resolve(.success([oldData]))
        await first.value
        XCTAssertTrue(lateRefresh.observedCancellation)
        XCTAssertEqual(vm.items, [newData])

        let changingProfile = Task { await vm.loadItems(server: before) }
        await fulfillment(of: [lateProfile.started], timeout: 2)
        vm.selectServer(after)
        XCTAssertTrue(vm.items.isEmpty)
        await vm.loadItems(server: after)
        let expectedMessage = vm.statusMessage
        lateProfile.resolve(.failure(URLError(.cannotConnectToHost)))
        await changingProfile.value
        XCTAssertTrue(lateProfile.observedCancellation)
        XCTAssertEqual(vm.items, [current])
        XCTAssertEqual(vm.statusMessage, expectedMessage)
        XCTAssertFalse(vm.isLoading)
    }

    @MainActor
    func testOverlappingDetailScopeAndRefreshKeepNewestItemAndMedia() async throws {
        let api = FixtureItemAPI()
        let one = try item(id: "one", name: "First")
        let two = try item(id: "two", name: "Second")
        let newer = try item(id: "two", name: "Refreshed second")
        let lateMedia = HeldItemRead<[ItemMediaRecord]>()
        let obsoleteRefresh = HeldItemRead<WardrobeItem>()
        let firstMedia = try media(id: "first-media", itemID: one.id)
        let secondMedia = try media(id: "second-media", itemID: two.id)
        let before = ItemDetailScope(server: ItemServerScope(baseURLString: origin, fingerprint: "old-pin"), itemID: one.id)
        let after = ItemDetailScope(server: ItemServerScope(baseURLString: origin, fingerprint: "new-pin"), itemID: two.id)
        let detail = detailViewModel(api)
        api.items = [{ one }, { two }, obsoleteRefresh.read, { newer }]
        api.media = [lateMedia.read, { [secondMedia] }, { [secondMedia] }]

        let first = Task { await detail.loadItem(before) }
        await fulfillment(of: [lateMedia.started], timeout: 2)
        await detail.loadItem(after)
        lateMedia.resolve(.success([firstMedia]))
        await first.value
        XCTAssertTrue(lateMedia.observedCancellation)
        XCTAssertEqual(detail.item, two)
        XCTAssertEqual(detail.media, [secondMedia])

        let refresh = Task { await detail.loadItem(after) }
        await fulfillment(of: [obsoleteRefresh.started], timeout: 2)
        await detail.loadItem(after)
        obsoleteRefresh.resolve(.success(two))
        await refresh.value
        XCTAssertTrue(obsoleteRefresh.observedCancellation)
        XCTAssertEqual(detail.item, newer)
        XCTAssertEqual(detail.media, [secondMedia])
        XCTAssertFalse(detail.isLoading)
        XCTAssertFalse(detail.isLoadingMedia)
    }

    @MainActor
    func testLateEditForSameItemIDCannotChangeNewServerProfile() async throws {
        let api = FixtureItemAPI()
        let oldRecord = try item(id: "shared-id", name: "Previous origin")
        let newRecord = try item(id: "shared-id", name: "Current origin")
        let savedOldRecord = try item(id: "shared-id", name: "Late edit")
        let oldScope = ItemDetailScope(server: ItemServerScope(baseURLString: origin, fingerprint: "old-pin"), itemID: oldRecord.id)
        let newScope = ItemDetailScope(server: ItemServerScope(baseURLString: origin, fingerprint: "new-pin"), itemID: newRecord.id)
        let held = HeldItemRead<WardrobeItem>()
        api.items = [{ oldRecord }, { newRecord }]
        api.media = [{ [] }, { [] }]
        api.update = held.read
        let detail = detailViewModel(api)
        await detail.loadItem(oldScope)
        let edit = Task { await detail.updateItem(original: oldRecord, draft: draft(name: "New name"), target: oldScope) }

        await fulfillment(of: [held.started], timeout: 2)
        await detail.loadItem(newScope)
        held.resolve(.success(savedOldRecord))
        let returned = await edit.value
        XCTAssertNil(returned)
        XCTAssertEqual(detail.item, newRecord)
        XCTAssertFalse(detail.isSaving)
    }

    @MainActor
    func testCancellationAndReturningToSameProfileRejectOldSuccess() async throws {
        let api = FixtureItemAPI()
        let server = ItemServerScope(baseURLString: origin, fingerprint: nil)
        let otherServer = ItemServerScope(baseURLString: "https://other.invalid", fingerprint: nil)
        let vm = ItemsViewModel(apiClient: api)
        vm.selectServer(server)
        let latest = try item(id: "latest", name: "Latest")
        let cancelled = HeldItemRead<[WardrobeItem]>()
        api.lists = [cancelled.read, { [latest] }]
        let load = Task { await vm.loadItems(server: server) }
        await fulfillment(of: [cancelled.started], timeout: 2)
        load.cancel()
        cancelled.resolve(.success([latest]))
        await load.value
        XCTAssertTrue(cancelled.observedCancellation)
        XCTAssertTrue(vm.items.isEmpty)

        let lateCreate = HeldItemRead<WardrobeItem>()
        api.create = lateCreate.read
        let request = ItemFormValidator.createRequest(from: draft(name: "Previous"))
        let create = Task { await vm.createItem(requestBody: request, server: server) }
        await fulfillment(of: [lateCreate.started], timeout: 2)
        vm.selectServer(otherServer)
        vm.selectServer(server)
        await vm.loadItems(server: server)
        let obsolete = try item(id: "previous", name: "Previous")
        lateCreate.resolve(.success(obsolete))
        let applied = await create.value
        XCTAssertFalse(applied)
        XCTAssertEqual(vm.items, [latest])
        XCTAssertFalse(vm.isCreating)
    }

    @MainActor
    private func detailViewModel(_ api: FixtureItemAPI) -> ItemDetailViewModel {
        ItemDetailViewModel(apiClient: api, mediaUploadClient: MediaUploadClient())
    }

    private func item(id: String, name: String) throws -> WardrobeItem {
        let json: [String: Any] = [
            "id": id, "name": name, "usage_contexts": [], "recorded_use_dates": [], "condition_issues": [],
            "needs_repair": false, "wear_count": 0, "created_at": "2024-01-03 00:00:00", "updated_at": "2024-01-03 00:00:00",
        ]
        return try JSONDecoder().decode(WardrobeItem.self, from: JSONSerialization.data(withJSONObject: json))
    }

    private func media(id: String, itemID: String) throws -> ItemMediaRecord {
        let json: [String: Any] = [
            "id": id, "item_id": itemID, "media_kind": "image", "relative_file_path": "media/fixture.png",
            "original_filename": "fixture.png", "mime_type": "image/png", "file_size_bytes": 100,
            "sort_order": 0, "created_at": "2024-01-03 00:00:00",
        ]
        return try JSONDecoder().decode(ItemMediaRecord.self, from: JSONSerialization.data(withJSONObject: json))
    }

    private func draft(name: String) -> ItemFormDraft {
        ItemFormDraft(
            name: name, category: "", subcategory: "", brand: "", size: "", colorPrimary: "", colorSecondary: "",
            material: "", season: "", usageContexts: "", formality: "", status: "", lifecycleState: "",
            rememberedLastUsed: "", recordedUseDates: "", productionDate: "", acquiredOn: "",
            purchasePrice: "", acquisitionSource: "", provenanceType: "", careInstructions: "", lastCleanedOn: "",
            lastRepairedOn: "", needsRepair: false, conditionLevel: "", conditionIssues: "",
            fitNotes: "", alterationNotes: "", notes: ""
        )
    }
}
