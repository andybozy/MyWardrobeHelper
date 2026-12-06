import SwiftUI
import PhotosUI

struct CreateItemView: View {
    private enum FocusField: Hashable {
        case manualImportContent
    }

    @Environment(\.dismiss) private var dismiss

    @ObservedObject var itemsViewModel: ItemsViewModel
    let server: ItemServerScope

    private var baseURLString: String { server.baseURLString }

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
    #if os(macOS)
    @State private var showsAnalysisFilePicker = false
    #endif
    @State private var analysisMessage = "Select a photo to let Codex suggest item fields."
    @State private var analysisWarnings: [String] = []
    @State private var createTask: Task<Void, Never>?
    @State private var analysisTask: Task<Void, Never>?
    @State private var bootstrapPrompt = ""
    @State private var manualImportContent = ""
    @State private var manualImportMessage = "Copy the reusable bootstrap prompt into your own ChatGPT chat, upload one item photo there, then paste the JSON response here."
    @State private var isImportingSuggestion = false
    @State private var createMessage = "Fill the item fields and choose Create."
    @State private var validationErrors: [ItemFormField: String] = [:]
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
                        matching: .images,
                        preferredItemEncoding: .compatible
                    ) {
                        Label("Select Photo", systemImage: "photo")
                    }
                    .disabled(analysisTask != nil)

                    #if os(macOS)
                    Button {
                        showsAnalysisFilePicker = true
                    } label: {
                        Label("Choose Image File", systemImage: "folder")
                    }
                    .disabled(analysisTask != nil)
                    #endif

                    if analysisTask != nil {
                        ProgressView()
                        Button("Cancel Analysis") { analysisTask?.cancel() }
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

                if !validationErrors.isEmpty {
                    Section("Fix These Fields") {
                        ForEach(validationSummaryFields) { field in
                            VStack(alignment: .leading, spacing: 2) {
                                Text(field.label)
                                    .font(.subheadline.weight(.semibold))
                                    .foregroundStyle(.red)
                                Text(validationErrors[field] ?? "")
                                    .font(.footnote)
                                    .foregroundStyle(.red)
                            }
                        }
                    }
                }

                Section("New Item") {
                    ItemFormTextInputRow(title: "Name", text: binding($name, field: .name), error: validationErrors[.name])
                        .accessibilityIdentifier("item.create.name")
                    ItemFormTextInputRow(title: "Category", text: $category, error: nil)
                    ItemFormTextInputRow(title: "Subcategory", text: $subcategory, error: nil)
                    ItemFormTextInputRow(title: "Brand", text: $brand, error: nil)
                    ItemFormTextInputRow(title: "Size", text: $size, error: nil)
                    ItemFormTextInputRow(title: "Primary color", text: $colorPrimary, error: nil)
                    ItemFormTextInputRow(title: "Secondary color", text: $colorSecondary, error: nil)
                    ItemFormTextInputRow(title: "Material", text: $material, error: nil)
                    ItemFormTextInputRow(title: "Season", text: $season, error: nil)
                    ItemFormTextInputRow(title: "Usage contexts", text: $usageContexts, error: nil, axis: .vertical)
                    ItemFormTextInputRow(title: "Formality", text: $formality, error: nil)
                    ItemFormTextInputRow(title: "Status", text: $status, error: nil)
                    ItemFormTextInputRow(title: "Lifecycle state", text: binding($lifecycleState, field: .lifecycleState), error: validationErrors[.lifecycleState])
                    ItemFormTextInputRow(title: "Remembered last use", text: $rememberedLastUsed, error: nil)
                    ItemFormTextInputRow(title: "Recorded use dates", text: binding($recordedUseDates, field: .recordedUseDates), error: validationErrors[.recordedUseDates], axis: .vertical)
                    ItemFormTextInputRow(title: "Production date", text: binding($productionDate, field: .productionDate), error: validationErrors[.productionDate])
                    ItemFormTextInputRow(title: "Acquired on", text: binding($acquiredOn, field: .acquiredOn), error: validationErrors[.acquiredOn])
                    ItemFormTextInputRow(title: "Purchase price", text: binding($purchasePrice, field: .purchasePrice), error: validationErrors[.purchasePrice])
                    ItemFormTextInputRow(title: "Acquisition source", text: $acquisitionSource, error: nil)
                    ItemFormTextInputRow(title: "Provenance type", text: binding($provenanceType, field: .provenanceType), error: validationErrors[.provenanceType])
                    ItemFormTextInputRow(title: "Care instructions", text: $careInstructions, error: nil, axis: .vertical)
                    ItemFormTextInputRow(title: "Last cleaned on", text: binding($lastCleanedOn, field: .lastCleanedOn), error: validationErrors[.lastCleanedOn])
                    ItemFormTextInputRow(title: "Last repaired on", text: binding($lastRepairedOn, field: .lastRepairedOn), error: validationErrors[.lastRepairedOn])
                    Toggle("Needs repair", isOn: $needsRepair)
                    ItemFormTextInputRow(title: "Condition level", text: binding($conditionLevel, field: .conditionLevel), error: validationErrors[.conditionLevel])
                    ItemFormTextInputRow(title: "Condition issues", text: $conditionIssues, error: nil, axis: .vertical)
                    ItemFormTextInputRow(title: "Fit notes", text: $fitNotes, error: nil, axis: .vertical)
                    ItemFormTextInputRow(title: "Alteration notes", text: $alterationNotes, error: nil, axis: .vertical)
                    ItemFormTextInputRow(title: "Notes", text: $notes, error: nil, axis: .vertical)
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
                        createTask = Task {
                            defer { createTask = nil }
                            let draft = currentDraft()
                            let localErrors = ItemFormValidator.validate(draft)
                            guard localErrors.isEmpty else {
                                validationErrors = localErrors
                                createMessage = "Fix the highlighted fields before creating the item."
                                return
                            }

                            validationErrors = [:]
                            createMessage = "Creating item through the backend..."
                            let created = await itemsViewModel.createItem(
                                requestBody: ItemFormValidator.createRequest(from: draft),
                                server: server
                            )
                            guard !Task.isCancelled else { return }
                            if created {
                                dismiss()
                            } else {
                                let mappedErrors = ItemFormValidator.fieldErrors(from: itemsViewModel.lastFormError)
                                if !mappedErrors.isEmpty {
                                    validationErrors = mappedErrors
                                }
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
                    .accessibilityIdentifier("item.create.submit")
                    .disabled(createTask != nil)
                }
            }
            #if os(macOS)
            .fileImporter(isPresented: $showsAnalysisFilePicker, allowedContentTypes: ApplePlatform.analysisPhotoTypes) { result in
                switch result {
                case let .success(url):
                    startAnalysis { try await PickerMediaImports.analysisPhoto(fromFile: url) }
                case let .failure(error):
                    analysisMessage = error.localizedDescription
                    analysisWarnings = []
                }
            }
            .fileDialogDefaultDirectory(URL.documentsDirectory)
            #endif
            .onChange(of: selectedAnalysisImage) { _, item in
                guard let item else { return }
                startAnalysis { try await PickerMediaImports.analysisPhoto(from: item) }
            }
            .onDisappear {
                createTask?.cancel()
                analysisTask?.cancel()
            }
        }
    }

    private func startAnalysis(prepare: @escaping @MainActor () async throws -> PendingMediaUpload) {
        guard analysisTask == nil else { return }
        guard !baseURLString.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            analysisMessage = "Save a backend URL in the Connection tab first."
            analysisWarnings = []
            return
        }

        analysisWarnings = []
        analysisMessage = "Preparing photo"
        analysisTask = Task {
            defer {
                selectedAnalysisImage = nil
                analysisTask = nil
            }
            do {
                let upload = try await prepare()
                try Task.checkCancellation()
                analysisMessage = "Analyzing photo"
                let suggestion = try await itemsViewModel.analyzeItemPhoto(
                    upload: upload,
                    baseURLString: baseURLString
                )
                try Task.checkCancellation()
                applySuggestion(suggestion)
                analysisMessage = suggestion.summary
                analysisWarnings = suggestion.warnings
            } catch {
                analysisMessage = Task.isCancelled || error is CancellationError
                    ? "Photo analysis cancelled."
                    : (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
            }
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
            ApplePlatform.copyToClipboard(bootstrap.prompt)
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
            validationErrors = ItemFormValidator.validate(currentDraft())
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

    private var validationSummaryFields: [ItemFormField] {
        ItemFormField.allCases.filter { validationErrors[$0] != nil }
    }

    private func binding(_ text: Binding<String>, field: ItemFormField) -> Binding<String> {
        Binding(
            get: { text.wrappedValue },
            set: { newValue in
                text.wrappedValue = newValue
                validationErrors[field] = nil
            }
        )
    }

    private func currentDraft() -> ItemFormDraft {
        ItemFormDraft(
            name: name,
            category: category,
            subcategory: subcategory,
            brand: brand,
            size: size,
            colorPrimary: colorPrimary,
            colorSecondary: colorSecondary,
            material: material,
            season: season,
            usageContexts: usageContexts,
            formality: formality,
            status: status,
            lifecycleState: lifecycleState,
            rememberedLastUsed: rememberedLastUsed,
            recordedUseDates: recordedUseDates,
            productionDate: productionDate,
            acquiredOn: acquiredOn,
            purchasePrice: purchasePrice,
            acquisitionSource: acquisitionSource,
            provenanceType: provenanceType,
            careInstructions: careInstructions,
            lastCleanedOn: lastCleanedOn,
            lastRepairedOn: lastRepairedOn,
            needsRepair: needsRepair,
            conditionLevel: conditionLevel,
            conditionIssues: conditionIssues,
            fitNotes: fitNotes,
            alterationNotes: alterationNotes,
            notes: notes
        )
    }
}
