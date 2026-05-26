import SwiftUI
import PhotosUI
import UIKit

struct CreateItemView: View {
    private enum FocusField: Hashable {
        case manualImportContent
    }

    @Environment(\.dismiss) private var dismiss

    @ObservedObject var itemsViewModel: ItemsViewModel
    let baseURLString: String

    @State private var name = ""
    @State private var category = ""
    @State private var subcategory = ""
    @State private var brand = ""
    @State private var size = ""
    @State private var colorPrimary = ""
    @State private var colorSecondary = ""
    @State private var material = ""
    @State private var season = ""
    @State private var usageContexts = ""
    @State private var formality = ""
    @State private var status = ""
    @State private var lifecycleState = ""
    @State private var rememberedLastUsed = ""
    @State private var recordedUseDates = ""
    @State private var productionDate = ""
    @State private var acquiredOn = ""
    @State private var purchasePrice = ""
    @State private var acquisitionSource = ""
    @State private var provenanceType = ""
    @State private var careInstructions = ""
    @State private var lastCleanedOn = ""
    @State private var lastRepairedOn = ""
    @State private var needsRepair = false
    @State private var conditionLevel = ""
    @State private var conditionIssues = ""
    @State private var fitNotes = ""
    @State private var alterationNotes = ""
    @State private var notes = ""
    @State private var selectedAnalysisImage: PhotosPickerItem?
    @State private var analysisMessage = "Select a photo to let Codex suggest item fields."
    @State private var analysisWarnings: [String] = []
    @State private var isAnalyzing = false
    @State private var bootstrapPrompt = ""
    @State private var manualImportContent = ""
    @State private var manualImportMessage = "Copy the reusable bootstrap prompt into your own ChatGPT chat, upload one item photo there, then paste the JSON response here."
    @State private var isImportingSuggestion = false
    @State private var createMessage = "Fill the item fields and tap Create."
    @FocusState private var focusedField: FocusField?

    var body: some View {
        NavigationStack {
            Form {
                Section("Photo Analysis") {
                    Text(analysisMessage)
                        .foregroundStyle(.secondary)

                    if !analysisWarnings.isEmpty {
                        ForEach(analysisWarnings, id: \.self) { warning in
                            Text(warning)
                                .font(.footnote)
                                .foregroundStyle(.secondary)
                        }
                    }

                    PhotosPicker(
                        selection: $selectedAnalysisImage,
                        matching: .images
                    ) {
                        Label("Select Photo", systemImage: "photo")
                    }

                    if isAnalyzing {
                        ProgressView("Analyzing photo")
                    }
                }

                Section("Personal ChatGPT") {
                    Text(manualImportMessage)
                        .foregroundStyle(.secondary)

                    Button("Copy Bootstrap Prompt") {
                        Task {
                            await copyBootstrapPrompt()
                        }
                    }

                    if !bootstrapPrompt.isEmpty {
                        Text("Bootstrap prompt")
                            .font(.footnote)
                            .foregroundStyle(.secondary)

                        TextEditor(text: .constant(bootstrapPrompt))
                            .frame(minHeight: 160)
                            .font(.footnote)
                            .fontDesign(.monospaced)
                            .textSelection(.enabled)
                    }

                    Text("Paste ChatGPT response")
                        .font(.footnote)
                        .foregroundStyle(.secondary)

                    ZStack(alignment: .topLeading) {
                        TextEditor(text: $manualImportContent)
                            .frame(minHeight: 160)
                            .font(.footnote.monospaced())
                            .focused($focusedField, equals: .manualImportContent)

                        if manualImportContent.isEmpty {
                            Text("Paste the full MWH_ITEM_SUGGESTION_V1 JSON response here.")
                                .font(.footnote)
                                .foregroundStyle(.tertiary)
                                .padding(.top, 8)
                                .padding(.leading, 5)
                                .allowsHitTesting(false)
                        }
                    }

                    Button("Import Pasted Response") {
                        Task {
                            await importManualSuggestion()
                        }
                    }
                    .disabled(isImportingSuggestion || manualImportContent.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)

                    if isImportingSuggestion {
                        ProgressView("Importing suggestion")
                    }
                }

                Section("New Item") {
                    TextField("Name", text: $name)
                    TextField("Category", text: $category)
                    TextField("Subcategory", text: $subcategory)
                    TextField("Brand", text: $brand)
                    TextField("Size", text: $size)
                    TextField("Primary color", text: $colorPrimary)
                    TextField("Secondary color", text: $colorSecondary)
                    TextField("Material", text: $material)
                    TextField("Season", text: $season)
                    TextField("Usage contexts", text: $usageContexts, axis: .vertical)
                    TextField("Formality", text: $formality)
                    TextField("Status", text: $status)
                    TextField("Lifecycle state", text: $lifecycleState)
                    TextField("Remembered last use", text: $rememberedLastUsed)
                    TextField("Recorded use dates", text: $recordedUseDates, axis: .vertical)
                    TextField("Production date", text: $productionDate)
                    TextField("Acquired on", text: $acquiredOn)
                    TextField("Purchase price", text: $purchasePrice)
                    TextField("Acquisition source", text: $acquisitionSource)
                    TextField("Provenance type", text: $provenanceType)
                    TextField("Care instructions", text: $careInstructions, axis: .vertical)
                    TextField("Last cleaned on", text: $lastCleanedOn)
                    TextField("Last repaired on", text: $lastRepairedOn)
                    Toggle("Needs repair", isOn: $needsRepair)
                    TextField("Condition level", text: $conditionLevel)
                    TextField("Condition issues", text: $conditionIssues, axis: .vertical)
                    TextField("Fit notes", text: $fitNotes, axis: .vertical)
                    TextField("Alteration notes", text: $alterationNotes, axis: .vertical)
                    TextField("Notes", text: $notes, axis: .vertical)
                }

                Section("Backend") {
                    Text("This creates the item through the backend JSON API. Either Codex photo analysis or a pasted ChatGPT response can prefill the form before you save it.")
                        .foregroundStyle(.secondary)
                }

                Section("Create Status") {
                    Text(createMessage)
                        .foregroundStyle(.secondary)
                }
            }
            .navigationTitle("Create Item")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        dismiss()
                    }
                }

                ToolbarItem(placement: .confirmationAction) {
                    Button {
                        Task {
                            createMessage = "Creating item through the backend..."
                            let created = await itemsViewModel.createItem(
                                requestBody: CreateItemRequest(
                                    name: name,
                                    category: category,
                                    subcategory: subcategory,
                                    brand: brand,
                                    size: size,
                                    colorPrimary: colorPrimary,
                                    colorSecondary: colorSecondary,
                                    material: material,
                                    season: season,
                                    usageContexts: splitList(usageContexts),
                                    formality: formality,
                                    status: status,
                                    lifecycleState: lifecycleState,
                                    currentLocationID: nil,
                                    rememberedLastUsed: rememberedLastUsed,
                                    recordedUseDates: splitList(recordedUseDates),
                                    productionDate: productionDate,
                                    acquiredOn: acquiredOn,
                                    purchasePrice: parsePrice(purchasePrice),
                                    acquisitionSource: acquisitionSource,
                                    provenanceType: provenanceType,
                                    careInstructions: careInstructions,
                                    lastCleanedOn: lastCleanedOn,
                                    lastRepairedOn: lastRepairedOn,
                                    needsRepair: needsRepair,
                                    conditionLevel: conditionLevel,
                                    conditionIssues: splitList(conditionIssues),
                                    fitNotes: fitNotes,
                                    alterationNotes: alterationNotes,
                                    notes: notes
                                ),
                                baseURLString: baseURLString
                            )
                            if created {
                                dismiss()
                            } else {
                                createMessage = itemsViewModel.statusMessage
                            }
                        }
                    } label: {
                        if itemsViewModel.isCreating {
                            ProgressView()
                        } else {
                            Text("Create")
                        }
                    }
                    .disabled(itemsViewModel.isCreating)
                }
            }
            .onChange(of: selectedAnalysisImage) { _, newValue in
                guard let newValue else {
                    return
                }

                Task {
                    await analyzePhoto(newValue)
                    selectedAnalysisImage = nil
                }
            }
        }
    }

    private func analyzePhoto(_ pickerItem: PhotosPickerItem) async {
        guard !baseURLString.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            analysisMessage = "Save a backend URL in the Connection tab first."
            analysisWarnings = []
            return
        }

        guard let data = try? await pickerItem.loadTransferable(type: Data.self) else {
            analysisMessage = "The selected photo could not be loaded."
            analysisWarnings = []
            return
        }

        let type = pickerItem.supportedContentTypes.first
        let mimeType = type?.preferredMIMEType ?? "image/jpeg"
        let fileExtension = type?.preferredFilenameExtension ?? "jpg"
        let upload = PendingMediaUpload(
            data: data,
            fileName: "analysis-\(UUID().uuidString).\(fileExtension)",
            mimeType: mimeType,
            caption: nil
        )

        isAnalyzing = true
        defer { isAnalyzing = false }

        do {
            let suggestion = try await itemsViewModel.analyzeItemPhoto(
                upload: upload,
                baseURLString: baseURLString
            )
            applySuggestion(suggestion)
            analysisMessage = suggestion.summary
            analysisWarnings = suggestion.warnings
        } catch {
            analysisMessage = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
            analysisWarnings = []
        }
    }

    private func copyBootstrapPrompt() async {
        guard !baseURLString.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            manualImportMessage = "Save a backend URL in the Connection tab first."
            return
        }

        do {
            let bootstrap = try await itemsViewModel.fetchItemSuggestionBootstrap(
                baseURLString: baseURLString
            )
            bootstrapPrompt = bootstrap.prompt
            UIPasteboard.general.string = bootstrap.prompt
            manualImportMessage = "Copied the reusable \(bootstrap.format) prompt to the clipboard."
        } catch {
            manualImportMessage = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
        }
    }

    private func importManualSuggestion() async {
        let trimmed = manualImportContent.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            manualImportMessage = "Paste a ChatGPT response first."
            return
        }

        focusedField = nil
        isImportingSuggestion = true
        manualImportMessage = "Importing pasted ChatGPT response..."
        defer { isImportingSuggestion = false }

        do {
            let suggestion = try await itemsViewModel.importExternalItemSuggestion(
                content: trimmed,
                baseURLString: baseURLString
            )
            applySuggestion(suggestion)
            analysisMessage = suggestion.summary
            analysisWarnings = suggestion.warnings
            manualImportMessage = "Imported the pasted ChatGPT response into the item form. Scroll down to review the prefilled fields before saving."
        } catch {
            manualImportMessage = "Import failed: \((error as? LocalizedError)?.errorDescription ?? error.localizedDescription)"
            focusedField = .manualImportContent
        }
    }

    private func applySuggestion(_ suggestion: ItemPhotoAnalysisSuggestion) {
        if let value = suggestion.name { name = value }
        if let value = suggestion.category { category = value }
        if let value = suggestion.subcategory { subcategory = value }
        if let value = suggestion.brand { brand = value }
        if let value = suggestion.size { size = value }
        if let value = suggestion.colorPrimary { colorPrimary = value }
        if let value = suggestion.colorSecondary { colorSecondary = value }
        if let value = suggestion.material { material = value }
        if let value = suggestion.season { season = value }
        if !suggestion.usageContexts.isEmpty { usageContexts = suggestion.usageContexts.joined(separator: ", ") }
        if let value = suggestion.formality { formality = value }
        if let value = suggestion.status { status = value }
        if let value = suggestion.lifecycleState { lifecycleState = value }
        if let value = suggestion.rememberedLastUsed { rememberedLastUsed = value }
        if !suggestion.recordedUseDates.isEmpty { recordedUseDates = suggestion.recordedUseDates.joined(separator: ", ") }
        if let value = suggestion.productionDate { productionDate = value }
        if let value = suggestion.acquiredOn { acquiredOn = value }
        if let value = suggestion.purchasePrice { purchasePrice = String(value) }
        if let value = suggestion.acquisitionSource { acquisitionSource = value }
        if let value = suggestion.provenanceType { provenanceType = value }
        if let value = suggestion.careInstructions { careInstructions = value }
        if let value = suggestion.lastCleanedOn { lastCleanedOn = value }
        if let value = suggestion.lastRepairedOn { lastRepairedOn = value }
        if let value = suggestion.needsRepair { needsRepair = value }
        if let value = suggestion.conditionLevel { conditionLevel = value }
        if !suggestion.conditionIssues.isEmpty { conditionIssues = suggestion.conditionIssues.joined(separator: ", ") }
        if let value = suggestion.fitNotes { fitNotes = value }
        if let value = suggestion.alterationNotes { alterationNotes = value }
        if let value = suggestion.notes { notes = value }
    }

    private func splitList(_ rawValue: String) -> [String] {
        rawValue
            .split(whereSeparator: { $0 == "," || $0 == "\n" })
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
    }

    private func parsePrice(_ rawValue: String) -> Double? {
        let trimmed = rawValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return nil
        }
        return Double(trimmed)
    }
}
