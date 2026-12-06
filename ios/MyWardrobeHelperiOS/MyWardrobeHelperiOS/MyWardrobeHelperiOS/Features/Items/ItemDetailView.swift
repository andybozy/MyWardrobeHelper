import SwiftUI
import PhotosUI
import Foundation

struct ItemDetailView: View {
    @Environment(\.dismiss) private var dismiss
    let itemID: String
    let baseURLString: String
    let onItemDeleted: (() -> Void)?

    @StateObject private var viewModel = ItemDetailViewModel()
    @State private var selectedMediaItems: [PhotosPickerItem] = []
    @State private var mediaCaption = ""
    @State private var mediaTransferTask: Task<Void, Never>?
    @State private var mediaPickerError: String?
    #if os(macOS)
    @State private var showsMediaFilePicker = false
    #endif
    @State private var isPresentingEditSheet = false
    @State private var isPresentingDeleteConfirmation = false

    var body: some View {
        List {
            if let item = viewModel.item {
                Section("Overview") {
                    LabeledContent("Name", value: item.name)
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
                    if viewModel.media.isEmpty {
                        Text("No media uploaded yet.")
                            .foregroundStyle(.secondary)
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
                                    Task {
                                        await viewModel.deleteMedia(
                                            itemID: itemID,
                                            mediaID: media.id,
                                            baseURLString: baseURLString
                                        )
                                    }
                                } label: {
                                    if viewModel.deletingMediaIDs.contains(media.id) {
                                        Label("Deleting", systemImage: "hourglass")
                                    } else {
                                        Label("Delete", systemImage: "trash")
                                    }
                                }
                                .disabled(viewModel.deletingMediaIDs.contains(media.id))
                            }
                        }
                    }

                    mediaUploadControls
                }
            } else {
                Section("Status") {
                    if viewModel.isLoading {
                        ProgressView("Loading item")
                    } else {
                        Text(viewModel.message)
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
                    .disabled(viewModel.isDeletingItem)
                }
            }
        }
        .task(id: itemID) {
            await viewModel.loadItem(id: itemID, baseURLString: baseURLString)
        }
        .sheet(isPresented: $isPresentingEditSheet) {
            if let item = viewModel.item {
                EditItemView(
                    item: item,
                    viewModel: viewModel,
                    baseURLString: baseURLString
                )
            }
        }
        .confirmationDialog(
            "Delete this item?",
            isPresented: $isPresentingDeleteConfirmation,
            titleVisibility: .visible
        ) {
            Button("Delete Item", role: .destructive) {
                Task {
                    let deleted = await viewModel.deleteItem(
                        itemID: itemID,
                        baseURLString: baseURLString
                    )
                    if deleted {
                        onItemDeleted?()
                        dismiss()
                    }
                }
            }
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
        #endif
        .onChange(of: selectedMediaItems) { _, items in
            guard !items.isEmpty else { return }
            startMediaTransfer { try await PickerMediaImports.itemMedia(from: items) }
        }
        .onDisappear {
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

        if let progress = viewModel.uploadProgress {
            switch progress {
            case .preparing:
                ProgressView("Preparing files")
            case let .sending(sent, total):
                if total > 0, sent >= 0 {
                    ProgressView("Uploading files", value: Double(min(sent, total)), total: Double(total))
                } else {
                    ProgressView("Uploading files")
                }
            case .processing:
                ProgressView("Waiting for the backend")
            }
        }

        if mediaTransferTask != nil {
            Button("Cancel Upload") { mediaTransferTask?.cancel() }
        }

        if let message = mediaPickerError ?? viewModel.mediaTransferMessage {
            Text(message)
                .font(.footnote)
                .foregroundStyle(.secondary)
        }
    }

    private func startMediaTransfer(
        prepare: @escaping @MainActor () async throws -> [PendingMediaUpload]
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
                itemID: itemID,
                baseURLString: baseURLString,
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
