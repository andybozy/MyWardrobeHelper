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

                    PhotosPicker(
                        selection: $selectedMediaItems,
                        maxSelectionCount: 6,
                        matching: .any(of: [.images, .videos])
                    ) {
                        Label("Select Photos or Videos", systemImage: "photo.on.rectangle")
                    }

                    if viewModel.isUploading {
                        ProgressView(value: viewModel.uploadProgress)
                        Text(viewModel.message)
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                    }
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
                ToolbarItem(placement: .topBarTrailing) {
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
                    itemID: itemID,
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
        .onChange(of: selectedMediaItems) { _, newItems in
            guard !newItems.isEmpty else {
                return
            }

            Task {
                let uploads = await buildUploads(from: newItems)
                selectedMediaItems = []
                await viewModel.uploadMedia(
                    itemID: itemID,
                    baseURLString: baseURLString,
                    uploads: uploads
                )
            }
        }
    }

    private func buildUploads(from pickerItems: [PhotosPickerItem]) async -> [PendingMediaUpload] {
        var uploads: [PendingMediaUpload] = []

        for item in pickerItems {
            guard let data = try? await item.loadTransferable(type: Data.self) else {
                continue
            }

            let type = item.supportedContentTypes.first
            let mimeType = type?.preferredMIMEType ?? "application/octet-stream"
            let fileExtension = type?.preferredFilenameExtension ?? "bin"
            let fileName = "upload-\(UUID().uuidString).\(fileExtension)"

            uploads.append(
                PendingMediaUpload(
                    data: data,
                    fileName: fileName,
                    mimeType: mimeType,
                    caption: nil
                )
            )
        }

        return uploads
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
