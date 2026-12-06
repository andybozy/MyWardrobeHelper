import Combine
import Foundation

@MainActor
final class ItemDetailViewModel: ObservableObject {
    @Published var item: WardrobeItem?
    @Published var media: [ItemMediaRecord] = []
    @Published private(set) var isLoading = false
    @Published private(set) var isLoadingMedia = false
    @Published var isSaving = false
    @Published var isDeletingItem = false
    @Published var deletingMediaIDs: Set<String> = []
    @Published private(set) var itemLoadError: String?
    @Published private(set) var itemActionError: String?
    @Published private(set) var mediaLoadError: String?
    @Published private(set) var uploadProgress: MediaUploadProgress?
    @Published private(set) var mediaTransferMessage: String?
    @Published var message = "Item detail has not loaded yet."

    private(set) var lastFormError: ServerErrorBody?

    private let apiClient: any ItemAPI
    private let mediaUploadClient: MediaUploadClient
    private let itemRead = ItemRead<WardrobeItem>()
    private let mediaRead = ItemRead<[ItemMediaRecord]>()
    private var scope: ItemDetailScope?
    private var scopeEpoch = UUID()

    init(apiClient: any ItemAPI, mediaUploadClient: MediaUploadClient, target: ItemDetailScope? = nil) {
        self.apiClient = apiClient
        self.mediaUploadClient = mediaUploadClient
        self.scope = target
    }

    convenience init(apiClient: APIClient, target: ItemDetailScope? = nil) {
        self.init(apiClient: apiClient, mediaUploadClient: MediaUploadClient(client: apiClient), target: target)
    }

    convenience init() {
        self.init(apiClient: APIClient())
    }

    func loadItem(_ target: ItemDetailScope) async {
        guard !Task.isCancelled else { return }
        selectTarget(target)
        cancelMediaRead()
        isLoading = true
        itemLoadError = nil

        let operation = itemRead.start { [apiClient] in
            let baseURL = try apiClient.normalizedBaseURL(from: target.server.baseURLString)
            return try await apiClient.fetchItem(id: target.itemID, baseURL: baseURL)
        }
        defer {
            if itemRead.isCurrent(operation) {
                cancelItemRead()
            }
        }

        do {
            let fetchedItem = try await operation.value()
            guard itemRead.isCurrent(operation), !Task.isCancelled else { return }
            item = fetchedItem
            isLoading = false
            message = "Item detail loaded from the backend."
            await loadMedia(target)
        } catch {
            guard itemRead.isCurrent(operation), !Task.isCancelled, !(error is CancellationError) else { return }
            if (error as? APIClientError)?.serverBody?.code == "ITEM_NOT_FOUND" {
                item = nil
                media = []
            }
            itemLoadError = visibleMessage(for: error)
        }
    }

    func loadMedia(_ target: ItemDetailScope) async {
        guard target == scope, item != nil, !Task.isCancelled else { return }
        isLoadingMedia = true
        mediaLoadError = nil

        let operation = mediaRead.start { [apiClient] in
            let baseURL = try apiClient.normalizedBaseURL(from: target.server.baseURLString)
            return try await apiClient.fetchItemMedia(itemID: target.itemID, baseURL: baseURL)
        }
        defer {
            if mediaRead.isCurrent(operation) {
                cancelMediaRead()
            }
        }

        do {
            let fetchedMedia = try await operation.value()
            guard mediaRead.isCurrent(operation), !Task.isCancelled else { return }
            media = fetchedMedia
        } catch {
            if mediaRead.isCurrent(operation), !Task.isCancelled, !(error is CancellationError) {
                mediaLoadError = visibleMessage(for: error)
            }
        }
    }

    func updateItem(
        original: WardrobeItem,
        draft: ItemFormDraft,
        target: ItemDetailScope
    ) async -> WardrobeItem? {
        guard scope == target, original.id == target.itemID, !isSaving, !isDeletingItem, !Task.isCancelled else { return nil }
        let epoch = scopeEpoch
        lastFormError = nil
        guard !draft.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            message = "Item name is required."
            return nil
        }

        isSaving = true
        defer { if scopeEpoch == epoch { isSaving = false } }

        do {
            let baseURL = try apiClient.normalizedBaseURL(from: target.server.baseURLString)
            let patch = try ItemFormValidator.patchRequest(from: draft, original: original)
            let updatedItem = try await apiClient.updateItem(
                id: target.itemID, requestBody: patch, baseURL: baseURL
            )
            guard scopeEpoch == epoch, !Task.isCancelled else { return nil }
            cancelItemRead()
            item = updatedItem
            itemLoadError = nil
            message = "Updated \(updatedItem.name) through the backend API."
            return updatedItem
        } catch {
            guard scopeEpoch == epoch, !Task.isCancelled, !(error is CancellationError) else { return nil }
            lastFormError = (error as? APIClientError)?.serverBody
            message = visibleMessage(for: error)
            return nil
        }
    }

    func uploadMedia(
        target: ItemDetailScope,
        caption: String?,
        prepare: @MainActor () async throws -> [PendingMediaUpload]
    ) async {
        guard scope == target, uploadProgress == nil, !Task.isCancelled else { return }
        let epoch = scopeEpoch
        mediaTransferMessage = nil
        uploadProgress = .preparing
        defer { if scopeEpoch == epoch { uploadProgress = nil } }

        var startedUpload = false
        do {
            let baseURL = try apiClient.normalizedBaseURL(from: target.server.baseURLString)
            let uploads = try await prepare()
            try Task.checkCancellation()
            guard scopeEpoch == epoch else { return }
            startedUpload = true
            let created = try await mediaUploadClient.uploadItemMedia(
                itemID: target.itemID, uploads: uploads, baseURL: baseURL, caption: caption
            ) { [weak self] progress in
                guard self?.scopeEpoch == epoch else { return }
                self?.uploadProgress = progress
            }

            try Task.checkCancellation()
            guard scopeEpoch == epoch else { return }
            cancelMediaRead()
            let existingIDs = Set(media.map(\.id))
            media.append(contentsOf: created.filter { !existingIDs.contains($0.id) })
            mediaTransferMessage = created.count == 1
                ? "Uploaded one media file."
                : "Uploaded \(created.count) media files."
        } catch {
            guard scopeEpoch == epoch else { return }
            if Task.isCancelled || error is CancellationError {
                mediaTransferMessage = startedUpload
                    ? "Upload stopped. Reopen this item to check the server result."
                    : "Media selection cancelled."
            } else {
                mediaTransferMessage = visibleMessage(for: error)
            }
        }
    }

    func deleteItem(_ target: ItemDetailScope) async -> Bool {
        guard scope == target, !isDeletingItem, !isSaving, !Task.isCancelled else { return false }
        let epoch = scopeEpoch
        itemActionError = nil
        isDeletingItem = true
        defer { if scopeEpoch == epoch { isDeletingItem = false } }

        do {
            let baseURL = try apiClient.normalizedBaseURL(from: target.server.baseURLString)
            try await apiClient.deleteItem(id: target.itemID, baseURL: baseURL)
            guard scopeEpoch == epoch, !Task.isCancelled else { return false }
            resetDetail()
            message = "Deleted the item from the backend."
            return true
        } catch {
            guard scopeEpoch == epoch, !Task.isCancelled, !(error is CancellationError) else { return false }
            itemActionError = visibleMessage(for: error)
            return false
        }
    }

    func deleteMedia(target: ItemDetailScope, mediaID: String) async {
        guard scope == target, !Task.isCancelled, deletingMediaIDs.insert(mediaID).inserted else { return }
        let epoch = scopeEpoch
        defer { if scopeEpoch == epoch { deletingMediaIDs.remove(mediaID) } }

        do {
            let baseURL = try apiClient.normalizedBaseURL(from: target.server.baseURLString)
            try await apiClient.deleteItemMedia(itemID: target.itemID, mediaID: mediaID, baseURL: baseURL)
            guard scopeEpoch == epoch, !Task.isCancelled else { return }
            cancelMediaRead()
            media.removeAll { $0.id == mediaID }
            mediaTransferMessage = "Deleted the media from the backend."
        } catch {
            if scopeEpoch == epoch, !Task.isCancelled, !(error is CancellationError) {
                mediaTransferMessage = visibleMessage(for: error)
            }
        }
    }

    private func selectTarget(_ target: ItemDetailScope) {
        guard scope != target else { return }
        scope = target
        resetDetail()
    }

    private func resetDetail() {
        scopeEpoch = UUID()
        cancelItemRead()
        cancelMediaRead()
        item = nil
        media = []
        itemLoadError = nil
        itemActionError = nil
        mediaLoadError = nil
        mediaTransferMessage = nil
        uploadProgress = nil
        isSaving = false
        isDeletingItem = false
        deletingMediaIDs = []
        lastFormError = nil
        message = "Item detail has not loaded yet."
    }

    private func cancelItemRead() {
        itemRead.cancel()
        isLoading = false
    }

    private func cancelMediaRead() {
        mediaRead.cancel()
        isLoadingMedia = false
    }

    private func visibleMessage(for error: Error) -> String {
        (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
    }
}
