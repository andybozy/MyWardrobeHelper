//
//  ContentView.swift
//  MyWardrobeHelperiOS
//
//  Created by Andrea Bozzato on 25/05/2026.
//

import SwiftUI

struct ContentView: View {
    @Environment(\.scenePhase) private var scenePhase
    @ObservedObject var viewModel: ConnectionViewModel
    let apiClient: APIClient
    @State private var selectedSection: CompanionSection = .connection

    var body: some View {
        TabView(selection: $selectedSection) {
            ConnectionView(viewModel: viewModel)
                .tabItem {
                    Label("Connection", systemImage: "network")
                }
                .tag(CompanionSection.connection)

            ItemsView(connectionViewModel: viewModel, apiClient: apiClient)
                .tabItem {
                    Label("Items", systemImage: "tshirt")
                }
                .tag(CompanionSection.items)

            TagsView(connectionViewModel: viewModel, apiClient: apiClient)
                .tabItem {
                    Label("Tags", systemImage: "tag")
                }
                .tag(CompanionSection.tags)
        }
        #if os(macOS)
        .focusedSceneValue(\.companionSection, $selectedSection)
        #endif
        .task(id: scenePhase) {
            await viewModel.updateScene(isActive: ApplePlatform.canMaintainSession(in: scenePhase))
        }
    }
}

struct ContentView_Previews: PreviewProvider {
    static var previews: some View {
        ContentView(viewModel: ConnectionViewModel(), apiClient: APIClient())
    }
}
