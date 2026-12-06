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

    var body: some View {
        TabView {
            ConnectionView(viewModel: viewModel)
                .tabItem {
                    Label("Connection", systemImage: "network")
                }

            ItemsView(connectionViewModel: viewModel)
                .tabItem {
                    Label("Items", systemImage: "tshirt")
                }

            TagsView(connectionViewModel: viewModel)
                .tabItem {
                    Label("Tags", systemImage: "tag")
                }
        }
        .task(id: scenePhase) {
            if ApplePlatform.canMaintainSession(in: scenePhase) {
                await viewModel.handleAppDidBecomeActive()
            } else {
                viewModel.suspendTrustedSessionHeartbeat()
            }
        }
    }
}

struct ContentView_Previews: PreviewProvider {
    static var previews: some View {
        ContentView(viewModel: ConnectionViewModel())
    }
}
