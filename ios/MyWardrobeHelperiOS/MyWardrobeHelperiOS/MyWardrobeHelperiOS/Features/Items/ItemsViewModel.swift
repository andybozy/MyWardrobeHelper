import Combine
import Foundation

@MainActor
final class ItemsViewModel: ObservableObject {
    @Published var items: [WardrobeItem] = []
    @Published var isLoading = false
    @Published var isCreating = false
    @Published var statusMessage = "Load items from the backend after saving a valid server profile."
    @Published var selectedItem: WardrobeItem?

    private(set) var lastFormError: ServerErrorBody?

    private let apiClient: APIClient

    init(apiClient: APIClient) {
        self.apiClient = apiClient
    }

    convenience init() {
        self.init(apiClient: APIClient())
    }

    func loadItems(baseURLString: String) async {
        guard !baseURLString.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            items = []
            statusMessage = "Enter and save a backend URL in the Connection tab first."
            return
        }

        isLoading = true
        defer { isLoading = false }

        do {
            let baseURL = try apiClient.normalizedBaseURL(from: baseURLString)
            let fetchedItems = try await apiClient.fetchItems(baseURL: baseURL)
            items = fetchedItems
            statusMessage = fetchedItems.isEmpty
                ? "Connected to the backend. No items exist yet."
                : "Loaded \(fetchedItems.count) item(s) from the backend."
        } catch {
            items = []
            statusMessage = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
        }
    }

    func createItem(
        requestBody: CreateItemRequest,
        baseURLString: String
    ) async -> Bool {
        lastFormError = nil
        let trimmedName = requestBody.name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedName.isEmpty else {
            statusMessage = "Item name is required."
            return false
        }

        isCreating = true
        defer { isCreating = false }

        do {
            let baseURL = try apiClient.normalizedBaseURL(from: baseURLString)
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
            selectedItem = createdItem
            await loadItems(baseURLString: baseURLString)
            statusMessage = "Created \(createdItem.name) from the backend API."
            return true
        } catch {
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
