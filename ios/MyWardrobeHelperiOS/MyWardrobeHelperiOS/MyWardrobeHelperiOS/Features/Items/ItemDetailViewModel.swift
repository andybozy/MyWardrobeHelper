import Combine
import Foundation

@MainActor
final class ItemDetailViewModel: ObservableObject {
    @Published var item: WardrobeItem?
    @Published var media: [ItemMediaRecord] = []
    @Published var isLoading = false
    @Published var isSaving = false
    @Published var isDeletingItem = false
    @Published var deletingMediaIDs: Set<String> = []
    @Published private(set) var uploadProgress: MediaUploadProgress?
    @Published private(set) var mediaTransferMessage: String?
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
        draft: ItemFormDraft,
        baseURLString: String
    ) async -> Bool {
        lastFormError = nil
        guard !draft.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            message = "Item name is required."
            return false
        }

        isSaving = true
        defer { isSaving = false }

        do {
            let baseURL = try apiClient.normalizedBaseURL(from: baseURLString)
            let patch = try ItemFormValidator.patchRequest(from: draft, original: original)
            let updatedItem = try await apiClient.updateItem(
                id: original.id, requestBody: patch, baseURL: baseURL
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
        caption: String?,
        prepare: @MainActor () async throws -> [PendingMediaUpload]
    ) async {
        guard uploadProgress == nil else { return }
        mediaTransferMessage = nil
        uploadProgress = .preparing
        defer { uploadProgress = nil }

        var startedUpload = false
        do {
            let baseURL = try apiClient.normalizedBaseURL(from: baseURLString)
            let uploads = try await prepare()
            try Task.checkCancellation()
            startedUpload = true
            let created = try await mediaUploadClient.uploadItemMedia(
                itemID: itemID,
                uploads: uploads,
                baseURL: baseURL,
                caption: caption
            ) { [weak self] progress in
                self?.uploadProgress = progress
            }

            try Task.checkCancellation()
            let existingIDs = Set(media.map(\.id))
            media.append(contentsOf: created.filter { !existingIDs.contains($0.id) })
            mediaTransferMessage = created.count == 1
                ? "Uploaded one media file."
                : "Uploaded \(created.count) media files."
        } catch {
            if Task.isCancelled || error is CancellationError {
                mediaTransferMessage = startedUpload
                    ? "Upload stopped. Reopen this item to check the server result."
                    : "Media selection cancelled."
            } else {
                mediaTransferMessage = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
            }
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
}
