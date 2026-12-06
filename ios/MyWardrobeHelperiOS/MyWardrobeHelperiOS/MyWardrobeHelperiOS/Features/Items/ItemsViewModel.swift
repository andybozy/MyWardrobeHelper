import Combine
import Foundation

struct ItemServerScope: Hashable, Identifiable {
    let baseURLString: String
    let fingerprint: String?

    var id: Self { self }
}

struct ItemDetailScope: Hashable {
    let server: ItemServerScope
    let itemID: String
}

@MainActor
protocol ItemAPI {
    func normalizedBaseURL(from rawValue: String) throws -> URL
    func fetchItems(baseURL: URL) async throws -> [WardrobeItem]
    func fetchItem(id: String, baseURL: URL) async throws -> WardrobeItem
    func createItem(_ requestBody: CreateItemRequest, baseURL: URL) async throws -> WardrobeItem
    func updateItem(id: String, requestBody: ItemPatchRequest, baseURL: URL) async throws -> WardrobeItem
    func deleteItem(id: String, baseURL: URL) async throws
    func fetchItemMedia(itemID: String, baseURL: URL) async throws -> [ItemMediaRecord]
    func deleteItemMedia(itemID: String, mediaID: String, baseURL: URL) async throws
    func analyzeItemPhoto(_ upload: PendingMediaUpload, baseURL: URL) async throws -> ItemPhotoAnalysisSuggestion
    func fetchItemSuggestionBootstrap(baseURL: URL) async throws -> ItemSuggestionBootstrapResponse
    func importItemSuggestion(content: String, baseURL: URL) async throws -> ItemPhotoAnalysisSuggestion
}

extension APIClient: ItemAPI {}

@MainActor
final class ItemRead<Value: Sendable> {
    struct Operation {
        let id = UUID()
        let task: Task<Value, Error>

        func value() async throws -> Value {
            let running = task
            return try await withTaskCancellationHandler {
                try await running.value
            } onCancel: {
                running.cancel()
            }
        }
    }

    private var active: Operation?

    func start(_ fetch: @escaping @MainActor () async throws -> Value) -> Operation {
        cancel()
        let operation = Operation(task: Task { try await fetch() })
        active = operation
        return operation
    }

    func isCurrent(_ operation: Operation) -> Bool { active?.id == operation.id }

    func finish(_ operation: Operation) {
        if isCurrent(operation) { active = nil }
    }

    func cancel() {
        active?.task.cancel()
        active = nil
    }
}

@MainActor
final class ItemsViewModel: ObservableObject {
    @Published var items: [WardrobeItem] = []
    @Published var isLoading = false
    @Published var isCreating = false
    @Published var statusMessage = "Load items from the backend after saving a valid server profile."

    private(set) var lastFormError: ServerErrorBody?

    private let apiClient: any ItemAPI
    private let listRead = ItemRead<[WardrobeItem]>()
    private var scope: ItemServerScope?
    private var scopeEpoch = UUID()

    init(apiClient: any ItemAPI) {
        self.apiClient = apiClient
    }

    convenience init() {
        self.init(apiClient: APIClient())
    }

    func selectServer(_ server: ItemServerScope) {
        guard scope != server else { return }
        scope = server
        scopeEpoch = UUID()
        cancelListRead()
        items = []
        isCreating = false
        lastFormError = nil
        statusMessage = "Load items from the backend after saving a valid server profile."
    }

    func loadItems(server: ItemServerScope) async {
        guard scope == server, !Task.isCancelled else { return }

        isLoading = true
        let operation = listRead.start { [apiClient] in
            let baseURL = try apiClient.normalizedBaseURL(from: server.baseURLString)
            return try await apiClient.fetchItems(baseURL: baseURL)
        }
        defer {
            if listRead.isCurrent(operation) {
                listRead.finish(operation)
                isLoading = false
            }
        }

        do {
            let fetchedItems = try await operation.value()
            guard listRead.isCurrent(operation), !Task.isCancelled else { return }
            items = fetchedItems
            statusMessage = fetchedItems.isEmpty
                ? "Connected to the backend. No items exist yet."
                : "Loaded \(fetchedItems.count) item(s) from the backend."
        } catch {
            if listRead.isCurrent(operation), !Task.isCancelled, !(error is CancellationError) {
                statusMessage = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
            }
        }
    }

    func recordItem(_ item: WardrobeItem, server: ItemServerScope) {
        guard scope == server else { return }
        cancelListRead()
        if let index = items.firstIndex(where: { $0.id == item.id }) {
            items[index] = item
        } else {
            let insertion = items.firstIndex { ($0.createdAt, $0.id) > (item.createdAt, item.id) } ?? items.endIndex
            items.insert(item, at: insertion)
        }
    }

    func removeItem(_ id: String, server: ItemServerScope) {
        guard scope == server else { return }
        cancelListRead()
        items.removeAll { $0.id == id }
        statusMessage = "Deleted the item from the backend."
    }

    private func cancelListRead() {
        listRead.cancel()
        isLoading = false
    }

    func createItem(
        requestBody: CreateItemRequest,
        server: ItemServerScope
    ) async -> Bool {
        guard scope == server, !isCreating, !Task.isCancelled else { return false }
        let epoch = scopeEpoch
        lastFormError = nil
        let trimmedName = requestBody.name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedName.isEmpty else {
            statusMessage = "Item name is required."
            return false
        }

        isCreating = true
        defer { if scopeEpoch == epoch { isCreating = false } }

        do {
            let baseURL = try apiClient.normalizedBaseURL(from: server.baseURLString)
            let createdItem = try await apiClient.createItem(
                CreateItemRequest(
                    name: trimmedName,
                    category: emptyToNil(requestBody.category),
                    subcategory: emptyToNil(requestBody.subcategory),
                    brand: emptyToNil(requestBody.brand),
                    size: emptyToNil(requestBody.size),
                    colorPrimary: emptyToNil(requestBody.colorPrimary),
                    colorSecondary: emptyToNil(requestBody.colorSecondary),
                    material: emptyToNil(requestBody.material),
                    season: emptyToNil(requestBody.season),
                    usageContexts: requestBody.usageContexts
                        .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                        .filter { !$0.isEmpty },
                    formality: emptyToNil(requestBody.formality),
                    status: emptyToNil(requestBody.status),
                    lifecycleState: emptyToNil(requestBody.lifecycleState),
                    currentLocationID: nil,
                    rememberedLastUsed: emptyToNil(requestBody.rememberedLastUsed),
                    recordedUseDates: requestBody.recordedUseDates
                        .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                        .filter { !$0.isEmpty },
                    productionDate: emptyToNil(requestBody.productionDate),
                    acquiredOn: emptyToNil(requestBody.acquiredOn),
                    purchasePrice: requestBody.purchasePrice,
                    acquisitionSource: emptyToNil(requestBody.acquisitionSource),
                    provenanceType: emptyToNil(requestBody.provenanceType),
                    careInstructions: emptyToNil(requestBody.careInstructions),
                    lastCleanedOn: emptyToNil(requestBody.lastCleanedOn),
                    lastRepairedOn: emptyToNil(requestBody.lastRepairedOn),
                    needsRepair: requestBody.needsRepair,
                    conditionLevel: emptyToNil(requestBody.conditionLevel),
                    conditionIssues: requestBody.conditionIssues
                        .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                        .filter { !$0.isEmpty },
                    fitNotes: emptyToNil(requestBody.fitNotes),
                    alterationNotes: emptyToNil(requestBody.alterationNotes),
                    notes: emptyToNil(requestBody.notes)
                ),
                baseURL: baseURL
            )
            guard scopeEpoch == epoch, !Task.isCancelled else { return false }
            recordItem(createdItem, server: server)
            statusMessage = "Created \(createdItem.name) from the backend API."
            return true
        } catch {
            guard scopeEpoch == epoch, !Task.isCancelled, !(error is CancellationError) else { return false }
            lastFormError = (error as? APIClientError)?.serverBody
            statusMessage = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
            return false
        }
    }

    func analyzeItemPhoto(
        upload: PendingMediaUpload,
        baseURLString: String
    ) async throws -> ItemPhotoAnalysisSuggestion {
        let baseURL = try apiClient.normalizedBaseURL(from: baseURLString)
        return try await apiClient.analyzeItemPhoto(upload, baseURL: baseURL)
    }

    func fetchItemSuggestionBootstrap(
        baseURLString: String
    ) async throws -> ItemSuggestionBootstrapResponse {
        let baseURL = try apiClient.normalizedBaseURL(from: baseURLString)
        return try await apiClient.fetchItemSuggestionBootstrap(baseURL: baseURL)
    }

    func importExternalItemSuggestion(
        content: String,
        baseURLString: String
    ) async throws -> ItemPhotoAnalysisSuggestion {
        let baseURL = try apiClient.normalizedBaseURL(from: baseURLString)
        return try await apiClient.importItemSuggestion(content: content, baseURL: baseURL)
    }

    private func emptyToNil(_ value: String?) -> String? {
        guard let value else {
            return nil
        }

        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }
}
