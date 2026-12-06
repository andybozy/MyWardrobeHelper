//
//  MyWardrobeHelperiOSApp.swift
//  MyWardrobeHelperiOS
//
//  Created by Andrea Bozzato on 25/05/2026.
//

import SwiftUI

@main
struct MyWardrobeHelperiOSApp: App {
    @StateObject private var connectionViewModel: ConnectionViewModel
    private let apiClient: APIClient

    init() {
        #if DEBUG && targetEnvironment(simulator)
        if let fixture = UITestFixture.makeIfRequested() {
            apiClient = fixture.apiClient
            _connectionViewModel = StateObject(wrappedValue: fixture.connectionViewModel)
            return
        }
        #endif
        let client = APIClient()
        apiClient = client
        _connectionViewModel = StateObject(wrappedValue: ConnectionViewModel(
            profileStore: ServerProfileStore(), apiClient: client
        ))
    }

    var body: some Scene {
        #if os(macOS)
        MacCompanionScene {
            ContentView(viewModel: connectionViewModel, apiClient: apiClient)
        }
        #else
        WindowGroup {
            ContentView(viewModel: connectionViewModel, apiClient: apiClient)
        }
        #endif
    }
}
