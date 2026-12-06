import SwiftUI

struct ItemsView: View {
    @ObservedObject var connectionViewModel: ConnectionViewModel
    let apiClient: APIClient

    @StateObject private var itemsViewModel: ItemsViewModel
    @State private var navigationPath: [String] = []
    @State private var createScope: ItemServerScope?

    init(connectionViewModel: ConnectionViewModel, apiClient: APIClient) {
        self.connectionViewModel = connectionViewModel
        self.apiClient = apiClient
        _itemsViewModel = StateObject(wrappedValue: ItemsViewModel(apiClient: apiClient))
    }

    init(connectionViewModel: ConnectionViewModel) {
        self.init(connectionViewModel: connectionViewModel, apiClient: APIClient())
    }

    private struct ListRequest: Hashable {
        let server: ItemServerScope
        let sessionID: String?
    }

    private var server: ItemServerScope {
        ItemServerScope(
            baseURLString: connectionViewModel.profile.baseURLString,
            fingerprint: connectionViewModel.profile.caFingerprint
        )
    }

    var body: some View {
        let request = ListRequest(server: server, sessionID: connectionViewModel.activeSession?.id)
        NavigationStack(path: $navigationPath) {
            List {
                Section("Backend Status") {
                    Text(itemsViewModel.statusMessage)
                        .foregroundStyle(.secondary)
                    Button("Reload Items") {
                        Task { await itemsViewModel.loadItems(server: request.server) }
                    }
                    .accessibilityIdentifier("items.reload")
                    .disabled(itemsViewModel.isLoading)
                }

                Section("Items") {
                    if itemsViewModel.items.isEmpty {
                        if itemsViewModel.isLoading {
                            ProgressView("Loading items")
                        } else {
                            Text("No items to display.")
                                .foregroundStyle(.secondary)
                        }
                    } else {
                        ForEach(itemsViewModel.items) { item in
                            NavigationLink(value: item.id) {
                                VStack(alignment: .leading, spacing: 4) {
                                    Text(item.name)
                                        .font(.headline)
                                    Text(summary(for: item))
                                        .font(.subheadline)
                                        .foregroundStyle(.secondary)
                                }
                            }
                            .accessibilityIdentifier("items.row.\(item.id)")
                        }
                    }
                }
            }
            .navigationTitle("Items")
            .navigationDestination(for: String.self) { id in
                let target = ItemDetailScope(server: request.server, itemID: id)
                ItemDetailView(
                    target: target, apiClient: apiClient,
                    onItemUpdated: { updated in itemsViewModel.recordItem(updated, server: target.server) },
                    onItemDeleted: { itemsViewModel.removeItem(id, server: target.server) }
                )
                .id(target)
            }
            .toolbar {
                ToolbarItem {
                    Button("Add Item") { createScope = request.server }
                        .accessibilityIdentifier("items.add")
                }
            }
            .sheet(item: $createScope) { selected in
                CreateItemView(itemsViewModel: itemsViewModel, server: selected)
            }
            .refreshable { await itemsViewModel.loadItems(server: request.server) }
            .task(id: request) {
                guard !Task.isCancelled else { return }
                itemsViewModel.selectServer(request.server)
                await itemsViewModel.loadItems(server: request.server)
            }
            .onChange(of: request.server) { _, selected in
                createScope = nil
                navigationPath.removeAll()
                itemsViewModel.selectServer(selected)
            }
        }
    }

    private func summary(for item: WardrobeItem) -> String {
        let parts = [
            item.category,
            item.brand,
            item.status
        ]
        .compactMap { $0 }
        .filter { !$0.isEmpty }

        return parts.isEmpty ? "No extra metadata yet" : parts.joined(separator: " · ")
    }
}
