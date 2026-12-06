import SwiftUI
import PhotosUI
import Foundation

struct ItemDetailView: View {
    @Environment(\.dismiss) private var dismiss
    let target: ItemDetailScope
    let onItemUpdated: (WardrobeItem) -> Void
    let onItemDeleted: () -> Void

    @StateObject private var viewModel: ItemDetailViewModel
    @State private var selectedMediaItems: [PhotosPickerItem] = []
    @State private var mediaCaption = ""
    @State private var deleteTask: Task<Void, Never>?
    @State private var mediaDeleteTasks: [String: Task<Void, Never>] = [:]
    @State private var mediaTransferTask: Task<Void, Never>?
    @State private var mediaPickerError: String?
    #if os(macOS)
    @State private var showsMediaFilePicker = false
    #endif
    @State private var isPresentingEditSheet = false
    @State private var isPresentingDeleteConfirmation = false

    init(
        target: ItemDetailScope, apiClient: APIClient,
        onItemUpdated: @escaping (WardrobeItem) -> Void, onItemDeleted: @escaping () -> Void
    ) {
        self.target = target
        self.onItemUpdated = onItemUpdated
        self.onItemDeleted = onItemDeleted
        _viewModel = StateObject(wrappedValue: ItemDetailViewModel(apiClient: apiClient, target: target))
    }

    var body: some View {
        List {
            if let item = viewModel.item {
                Section("Overview") {
                    LabeledContent("Name", value: item.name)
                        .accessibilityIdentifier("item.detail.name")
                    LabeledContent("Category", value: item.category ?? "Not set")
                    LabeledContent("Brand", value: item.brand ?? "Not set")
                    LabeledContent("Status", value: item.status ?? "Not set")
                    LabeledContent("Lifecycle", value: item.lifecycleState ?? "Not set")
                }

                Section("Details") {
                    LabeledContent("Subcategory", value: item.subcategory ?? "Not set")
                    LabeledContent("Size", value: item.size ?? "Not set")
                    LabeledContent("Primary color", value: item.colorPrimary ?? "Not set")
                    LabeledContent("Material", value: item.material ?? "Not set")
                    LabeledContent("Season", value: item.season ?? "Not set")
                    LabeledContent("Usage contexts", value: listLabel(item.usageContexts))
                    LabeledContent("Condition level", value: item.conditionLevel ?? "Not set")
                    LabeledContent("Condition issues", value: listLabel(item.conditionIssues))
                    LabeledContent("Fit notes", value: item.fitNotes ?? "Not set")
                    LabeledContent("Alteration notes", value: item.alterationNotes ?? "Not set")
                    LabeledContent("Current location id", value: item.currentLocationID ?? "Not set")
                }

                Section("Lifecycle") {
                    LabeledContent("Remembered last use", value: item.rememberedLastUsed ?? "Not set")
                    LabeledContent("Recorded use dates", value: listLabel(item.recordedUseDates))
                    LabeledContent("Last used on", value: item.lastUsedOn ?? "Not set")
                    LabeledContent("Wear count", value: "\(item.wearCount)")
                    LabeledContent("Purchase price", value: currencyLabel(item.purchasePrice))
                    LabeledContent("Cost per wear", value: currencyLabel(item.costPerWear))
                    LabeledContent("Production date", value: item.productionDate ?? "Not set")
                    LabeledContent("Acquired on", value: item.acquiredOn ?? "Not set")
                    LabeledContent("Acquisition source", value: item.acquisitionSource ?? "Not set")
                    LabeledContent("Provenance", value: item.provenanceType ?? "Not set")
                }

                Section("Care") {
                    LabeledContent("Care instructions", value: item.careInstructions ?? "Not set")
                    LabeledContent("Last cleaned", value: item.lastCleanedOn ?? "Not set")
                    LabeledContent("Last repaired", value: item.lastRepairedOn ?? "Not set")
                    LabeledContent("Needs repair", value: item.needsRepair ? "Yes" : "No")
                }

                Section("Backend Metadata") {
                    LabeledContent("Item id", value: item.id)
                    LabeledContent("Created", value: item.createdAt)
                    LabeledContent("Updated", value: item.updatedAt)
                    if let notes = item.notes, !notes.isEmpty {
                        Text(notes)
                    }
                }

                Section("Media") {
                    let needsUploadCheck = viewModel.mediaFileOutcomes.contains { $0.status == .unconfirmed }
                    if let error = viewModel.mediaLoadError {
                        Text(error)
                            .foregroundStyle(.secondary)
                            .accessibilityIdentifier("item.detail.media-error")
                    }
                    if viewModel.mediaLoadError != nil || needsUploadCheck {
                        Button("Reload Media") { Task { await viewModel.loadMedia(target) } }
                            .accessibilityIdentifier("item.media.reload")
                    }
                    if viewModel.isLoadingMedia {
                        ProgressView("Loading media")
                    }
                    if viewModel.media.isEmpty {
                        if !viewModel.isLoadingMedia && viewModel.mediaLoadError == nil && !needsUploadCheck {
                            Text("No media uploaded yet.")
                                .foregroundStyle(.secondary)
                        }
                    } else {
                        ForEach(viewModel.media) { media in
                            VStack(alignment: .leading, spacing: 4) {
                                Text(media.originalFilename)
                                    .font(.headline)
                                Text("\(media.mediaKind) · \(media.mimeType)")
                                    .font(.subheadline)
                                    .foregroundStyle(.secondary)
                                if let caption = media.caption, !caption.isEmpty {
                                    Text(caption)
                                        .font(.footnote)
                                        .foregroundStyle(.secondary)
                                }
                            }
                            .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                                Button(role: .destructive) {
                                    mediaDeleteTasks[media.id] = Task {
                                        defer { mediaDeleteTasks[media.id] = nil }
                                        await viewModel.deleteMedia(
                                            target: target,
                                            mediaID: media.id
                                        )
                                    }
                                } label: {
                                    if viewModel.deletingMediaIDs.contains(media.id) {
                                        Label("Deleting", systemImage: "hourglass")
                                    } else {
                                        Label("Delete", systemImage: "trash")
                                    }
                                }
                                .disabled(mediaDeleteTasks[media.id] != nil)
                            }
                        }
                    }

                    mediaUploadControls
                }
                if let error = viewModel.itemActionError ?? viewModel.itemLoadError {
                    Section("Item Status") { Text(error).foregroundStyle(.secondary) }
                }
            } else {
                Section("Status") {
                    if viewModel.isLoading {
                        ProgressView("Loading item")
                    } else {
                        Text(viewModel.itemLoadError ?? viewModel.message)
                            .foregroundStyle(.secondary)
                    }
                }
            }
        }
        .navigationTitle("Item Detail")
        .toolbar {
            if viewModel.item != nil {
                ToolbarItem {
                    Button("Edit") {
                        isPresentingEditSheet = true
                    }
                    .accessibilityIdentifier("item.detail.edit")
                    .disabled(viewModel.isDeletingItem)
                }
                ToolbarItem(placement: ApplePlatform.destructiveToolbarPlacement) {
                    Button(role: .destructive) {
                        isPresentingDeleteConfirmation = true
                    } label: {
                        if viewModel.isDeletingItem {
                            ProgressView()
                        } else {
                            Image(systemName: "trash")
                        }
                    }
                    .accessibilityLabel("Delete Item")
                    .accessibilityIdentifier("item.detail.delete")
                    .disabled(deleteTask != nil || viewModel.isSaving)
                }
            }
        }
        .task(id: target) { await viewModel.loadItem(target) }
        .refreshable { await viewModel.loadItem(target) }
        .sheet(isPresented: $isPresentingEditSheet) {
            if let item = viewModel.item {
                EditItemView(
                    item: item,
                    viewModel: viewModel,
                    target: target,
                    onItemUpdated: onItemUpdated
                )
            }
        }
        .confirmationDialog(
            "Delete this item?",
            isPresented: $isPresentingDeleteConfirmation,
            titleVisibility: .visible
        ) {
            Button("Delete Item", role: .destructive) {
                deleteTask = Task {
                    defer { deleteTask = nil }
                    if await viewModel.deleteItem(target), !Task.isCancelled {
                        onItemDeleted()
                        dismiss()
                    }
                }
            }
            .accessibilityIdentifier("item.detail.confirm-delete")
        } message: {
            Text("This removes the item, its media metadata, attached media files, and cascaded packing or movement records from the backend.")
        }
        #if os(macOS)
        .fileImporter(
            isPresented: $showsMediaFilePicker,
            allowedContentTypes: ApplePlatform.itemMediaTypes,
            allowsMultipleSelection: true
        ) { result in
            switch result {
            case let .success(urls):
                startMediaTransfer { try await PickerMediaImports.itemMedia(fromFiles: urls) }
            case let .failure(error):
                mediaPickerError = error.localizedDescription
            }
        }
        .fileDialogDefaultDirectory(URL.documentsDirectory)
        #endif
        .onChange(of: selectedMediaItems) { _, items in
            guard !items.isEmpty else { return }
            startMediaTransfer { try await PickerMediaImports.itemMedia(from: items) }
        }
        .onDisappear {
            deleteTask?.cancel()
            mediaDeleteTasks.values.forEach { $0.cancel() }
            mediaTransferTask?.cancel()
        }
    }

    @ViewBuilder
    private var mediaUploadControls: some View {
        TextField("Caption for the selected files (optional)", text: $mediaCaption)
            .disabled(mediaTransferTask != nil)

        PhotosPicker(
            selection: $selectedMediaItems,
            maxSelectionCount: MediaUploadLimits.maximumFiles,
            matching: .any(of: [.images, .videos]),
            preferredItemEncoding: .current
        ) {
            Label("Select Photos or Videos", systemImage: "photo.on.rectangle")
        }
        .disabled(mediaTransferTask != nil)

        #if os(macOS)
        Button {
            showsMediaFilePicker = true
        } label: {
            Label("Choose Media Files", systemImage: "folder")
        }
        .disabled(mediaTransferTask != nil)
        #endif

        #if DEBUG && targetEnvironment(simulator)
        if UITestFixture.isMediaFixtureRequested {
            Button("Load media fixture") {
                startMediaTransfer {
                    try await UITestFixture.withSyntheticMedia { urls in
                        try await PickerMediaImports.itemMedia(fromFiles: urls)
                    }
                }
            }
            .accessibilityIdentifier("item.test-media-selection")
            .disabled(mediaTransferTask != nil)
        }
        #endif

        if viewModel.isCancellingUpload {
            ProgressView("Cancelling transfer")
                .accessibilityIdentifier("item.media.upload-progress")
        } else if let progress = viewModel.uploadProgress {
            Group {
                switch progress {
                case .preparing:
                    ProgressView("Preparing files")
                case let .sending(sent, total):
                    if total > 0, sent >= 0 {
                        let amount = ByteCountFormatter.string(fromByteCount: sent, countStyle: .file)
                        let limit = ByteCountFormatter.string(fromByteCount: total, countStyle: .file)
                        ProgressView("Sending \(amount) of \(limit)", value: Double(min(sent, total)), total: Double(total))
                    } else {
                        ProgressView("Uploading files")
                    }
                case .processing:
                    ProgressView("Waiting for the backend")
                }
            }
            .accessibilityIdentifier("item.media.upload-progress")
        }

        if mediaTransferTask != nil {
            Button("Cancel Upload") {
                viewModel.noteMediaCancellation()
                mediaTransferTask?.cancel()
            }
            .disabled(viewModel.isCancellingUpload)
            .accessibilityIdentifier("item.media.cancel-upload")
        }

        if let message = mediaPickerError ?? viewModel.mediaTransferMessage {
            Text(message)
                .font(.footnote)
                .foregroundStyle(.secondary)
                .accessibilityIdentifier("item.media.transfer-message")
        }

        ForEach(viewModel.mediaFileOutcomes) { file in
            VStack(alignment: .leading, spacing: 4) {
                Text(file.name)
                    .font(.subheadline)
                    .accessibilityIdentifier("item.media.outcome-file.\(file.id)")
                Text(file.status.label)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("item.media.outcome.\(file.id)")
            }
        }
    }

    private func startMediaTransfer(
        prepare: @escaping @MainActor () async throws -> PreparedMediaSelection
    ) {
        guard mediaTransferTask == nil else { return }
        mediaPickerError = nil
        let caption = mediaCaption.trimmingCharacters(in: .whitespacesAndNewlines)
        mediaTransferTask = Task {
            defer {
                selectedMediaItems = []
                mediaTransferTask = nil
            }
            await viewModel.uploadMedia(
                target: target,
                caption: caption.isEmpty ? nil : caption,
                prepare: prepare
            )
        }
    }

    private func listLabel(_ values: [String]) -> String {
        values.isEmpty ? "Not set" : values.joined(separator: ", ")
    }

    private func currencyLabel(_ value: Double?) -> String {
        guard let value else {
            return "Not set"
        }
        return String(format: "%.2f", value)
    }
}
