import SwiftUI

struct EditItemView: View {
    @Environment(\.dismiss) private var dismiss

    @ObservedObject var viewModel: ItemDetailViewModel
    let itemID: String
    let baseURLString: String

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

    init(item: WardrobeItem, viewModel: ItemDetailViewModel, itemID: String, baseURLString: String) {
        self.viewModel = viewModel
        self.itemID = itemID
        self.baseURLString = baseURLString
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
                Section("Edit Item") {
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
                        Task {
                            let updated = await viewModel.updateItem(
                                itemID: itemID,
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
                            if updated {
                                dismiss()
                            }
                        }
                    } label: {
                        if viewModel.isSaving {
                            ProgressView()
                        } else {
                            Text("Save")
                        }
                    }
                    .disabled(viewModel.isSaving)
                }
            }
        }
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
