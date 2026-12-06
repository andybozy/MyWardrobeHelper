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

    var body: some View {
        TabView {
            ConnectionView(viewModel: viewModel)
                .tabItem {
                    Label("Connection", systemImage: "network")
                }

            ItemsView(connectionViewModel: viewModel, apiClient: apiClient)
                .tabItem {
                    Label("Items", systemImage: "tshirt")
                }

            TagsView(connectionViewModel: viewModel)
                .tabItem {
                    Label("Tags", systemImage: "tag")
                }
        }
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
