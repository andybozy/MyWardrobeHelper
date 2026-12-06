import Combine
import Foundation

@MainActor
final class ItemDetailViewModel: ObservableObject {
    @Published var item: WardrobeItem?
    @Published var media: [ItemMediaRecord] = []
    @Published var isLoading = false
    @Published var isSaving = false
    @Published var isUploading = false
    @Published var isDeletingItem = false
    @Published var deletingMediaIDs: Set<String> = []
    @Published var uploadProgress: Double = 0
    @Published var message = "Item detail has not loaded yet."

    private(set) var lastFormError: ServerErrorBody?

    private let apiClient: APIClient
    private let mediaUploadClient: MediaUploadClient

    init(apiClient: APIClient, mediaUploadClient: MediaUploadClient) {
        self.apiClient = apiClient
        self.mediaUploadClient = mediaUploadClient
    }

    convenience init() {
        self.init(
            apiClient: APIClient(),
            mediaUploadClient: MediaUploadClient()
        )
    }

    func loadItem(id: String, baseURLString: String) async {
        guard !baseURLString.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            message = "Save a backend URL in the Connection tab first."
            item = nil
            return
        }

        isLoading = true
        defer { isLoading = false }

        do {
            let baseURL = try apiClient.normalizedBaseURL(from: baseURLString)
            let fetchedItem = try await apiClient.fetchItem(id: id, baseURL: baseURL)
            let fetchedMedia = try await apiClient.fetchItemMedia(itemID: id, baseURL: baseURL)
            item = fetchedItem
            media = fetchedMedia
            message = fetchedMedia.isEmpty
                ? "Item detail loaded from the backend."
                : "Item detail and media loaded from the backend."
        } catch {
            item = nil
            media = []
            message = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
        }
    }

    func updateItem(
        original: WardrobeItem,
        requestBody: CreateItemRequest,
        baseURLString: String
    ) async -> Bool {
        lastFormError = nil
        let trimmedName = requestBody.name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedName.isEmpty else {
            message = "Item name is required."
            return false
        }

        isSaving = true
        defer { isSaving = false }

        do {
            let baseURL = try apiClient.normalizedBaseURL(from: baseURLString)
            let edited = CreateItemRequest(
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
            )
            let updatedItem = try await apiClient.updateItem(
                id: original.id, requestBody: try ItemPatchRequest(original: original, edited: edited), baseURL: baseURL
            )
            item = updatedItem
            message = "Updated \(updatedItem.name) through the backend API."
            return true
        } catch {
            lastFormError = (error as? APIClientError)?.serverBody
            message = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
            return false
        }
    }

    func uploadMedia(
        itemID: String,
        baseURLString: String,
        uploads: [PendingMediaUpload]
    ) async {
        guard !uploads.isEmpty else {
            message = "Select at least one image or video first."
            return
        }

        isUploading = true
        uploadProgress = 0
        defer {
            isUploading = false
            uploadProgress = 0
        }

        do {
            let baseURL = try apiClient.normalizedBaseURL(from: baseURLString)
            _ = try await mediaUploadClient.uploadItemMedia(
                itemID: itemID,
                uploads: uploads,
                baseURL: baseURL
            ) { [weak self] progress, text in
                Task { @MainActor [weak self] in
                    self?.uploadProgress = progress
                    self?.message = text
                }
            }

            await loadItem(id: itemID, baseURLString: baseURLString)
            message = "Uploaded \(uploads.count) media file(s) to the backend."
        } catch {
            message = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
        }
    }

    func deleteItem(itemID: String, baseURLString: String) async -> Bool {
        isDeletingItem = true
        defer { isDeletingItem = false }

        do {
            let baseURL = try apiClient.normalizedBaseURL(from: baseURLString)
            try await apiClient.deleteItem(id: itemID, baseURL: baseURL)
            item = nil
            media = []
            message = "Deleted the item from the backend."
            return true
        } catch {
            message = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
            return false
        }
    }

    func deleteMedia(itemID: String, mediaID: String, baseURLString: String) async {
        deletingMediaIDs.insert(mediaID)
        defer { deletingMediaIDs.remove(mediaID) }

        do {
            let baseURL = try apiClient.normalizedBaseURL(from: baseURLString)
            try await apiClient.deleteItemMedia(itemID: itemID, mediaID: mediaID, baseURL: baseURL)
            media.removeAll { $0.id == mediaID }
            message = media.isEmpty
                ? "Deleted the media from the backend. No media remains on this item."
                : "Deleted the media from the backend."
        } catch {
            message = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
        }
    }

    private func emptyToNil(_ value: String?) -> String? {
        guard let value else {
            return nil
        }

        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }
}
