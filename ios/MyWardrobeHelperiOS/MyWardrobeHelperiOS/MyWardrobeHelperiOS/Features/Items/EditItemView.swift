import SwiftUI

struct EditItemView: View {
    @Environment(\.dismiss) private var dismiss

    @ObservedObject var viewModel: ItemDetailViewModel
    let target: ItemDetailScope
    let onItemUpdated: (WardrobeItem) -> Void

    @State private var original: WardrobeItem
    @State private var name: String
    @State private var category: String
    @State private var subcategory: String
    @State private var brand: String
    @State private var size: String
    @State private var colorPrimary: String
    @State private var colorSecondary: String
    @State private var material: String
    @State private var season: String
    @State private var usageContexts: String
    @State private var formality: String
    @State private var status: String
    @State private var lifecycleState: String
    @State private var rememberedLastUsed: String
    @State private var recordedUseDates: String
    @State private var productionDate: String
    @State private var acquiredOn: String
    @State private var purchasePrice: String
    @State private var acquisitionSource: String
    @State private var provenanceType: String
    @State private var careInstructions: String
    @State private var lastCleanedOn: String
    @State private var lastRepairedOn: String
    @State private var needsRepair: Bool
    @State private var conditionLevel: String
    @State private var conditionIssues: String
    @State private var fitNotes: String
    @State private var alterationNotes: String
    @State private var notes: String
    @State private var saveTask: Task<Void, Never>?
    @State private var validationErrors: [ItemFormField: String] = [:]

    init(
        item: WardrobeItem, viewModel: ItemDetailViewModel, target: ItemDetailScope,
        onItemUpdated: @escaping (WardrobeItem) -> Void
    ) {
        self.viewModel = viewModel
        self.target = target
        self.onItemUpdated = onItemUpdated
        _original = State(initialValue: item)
        _name = State(initialValue: item.name)
        _category = State(initialValue: item.category ?? "")
        _subcategory = State(initialValue: item.subcategory ?? "")
        _brand = State(initialValue: item.brand ?? "")
        _size = State(initialValue: item.size ?? "")
        _colorPrimary = State(initialValue: item.colorPrimary ?? "")
        _colorSecondary = State(initialValue: item.colorSecondary ?? "")
        _material = State(initialValue: item.material ?? "")
        _season = State(initialValue: item.season ?? "")
        _usageContexts = State(initialValue: item.usageContexts.joined(separator: ", "))
        _formality = State(initialValue: item.formality ?? "")
        _status = State(initialValue: item.status ?? "")
        _lifecycleState = State(initialValue: item.lifecycleState ?? "")
        _rememberedLastUsed = State(initialValue: item.rememberedLastUsed ?? "")
        _recordedUseDates = State(initialValue: item.recordedUseDates.joined(separator: ", "))
        _productionDate = State(initialValue: item.productionDate ?? "")
        _acquiredOn = State(initialValue: item.acquiredOn ?? "")
        _purchasePrice = State(initialValue: item.purchasePrice.map { String($0) } ?? "")
        _acquisitionSource = State(initialValue: item.acquisitionSource ?? "")
        _provenanceType = State(initialValue: item.provenanceType ?? "")
        _careInstructions = State(initialValue: item.careInstructions ?? "")
        _lastCleanedOn = State(initialValue: item.lastCleanedOn ?? "")
        _lastRepairedOn = State(initialValue: item.lastRepairedOn ?? "")
        _needsRepair = State(initialValue: item.needsRepair)
        _conditionLevel = State(initialValue: item.conditionLevel ?? "")
        _conditionIssues = State(initialValue: item.conditionIssues.joined(separator: ", "))
        _fitNotes = State(initialValue: item.fitNotes ?? "")
        _alterationNotes = State(initialValue: item.alterationNotes ?? "")
        _notes = State(initialValue: item.notes ?? "")
    }

    var body: some View {
        NavigationStack {
            Form {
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

                Section("Edit Item") {
                    ItemFormTextInputRow(title: "Name", text: binding($name, field: .name), error: validationErrors[.name])
                        .accessibilityIdentifier("item.edit.name")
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

                Section("Status") {
                    Text(viewModel.message)
                        .foregroundStyle(.secondary)
                }
            }
            .navigationTitle("Edit Item")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        dismiss()
                    }
                }

                ToolbarItem(placement: .confirmationAction) {
                    Button {
                        saveTask = Task {
                            defer { saveTask = nil }
                            let draft = currentDraft()
                            let localErrors = ItemFormValidator.validate(draft, original: original)
                            guard localErrors.isEmpty else {
                                validationErrors = localErrors
                                viewModel.message = "Fix the highlighted fields before saving the item."
                                return
                            }

                            validationErrors = [:]
                            let updated = await viewModel.updateItem(
                                original: original,
                                draft: draft,
                                target: target
                            )
                            guard !Task.isCancelled else { return }
                            if let updated {
                                onItemUpdated(updated)
                                dismiss()
                            } else {
                                let mappedErrors = ItemFormValidator.fieldErrors(from: viewModel.lastFormError)
                                if !mappedErrors.isEmpty {
                                    validationErrors = mappedErrors
                                }
                            }
                        }
                    } label: {
                        if viewModel.isSaving {
                            ProgressView()
                        } else {
                            Text("Save")
                        }
                    }
                    .accessibilityIdentifier("item.edit.submit")
                    .disabled(saveTask != nil)
                }
            }
            .onDisappear { saveTask?.cancel() }
        }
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
