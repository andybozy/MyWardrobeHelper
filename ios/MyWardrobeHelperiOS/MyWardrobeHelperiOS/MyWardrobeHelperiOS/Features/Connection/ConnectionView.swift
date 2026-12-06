import SwiftUI

struct ConnectionView: View {
    @ObservedObject var viewModel: ConnectionViewModel
    @State private var showsForgetConfirmation = false

    var body: some View {
        NavigationStack {
            Form {
                Section("Backend Profile") {
                    TextField("Profile name", text: $viewModel.draftDisplayName)
                    TextField(ApplePlatform.backendURLExample, text: $viewModel.draftURL)
                        .autocorrectionDisabled()

                    TextField("Server CA SHA-256 fingerprint", text: $viewModel.draftCAFingerprint)
                        .autocorrectionDisabled()
                    Text("For HTTPS, compare the CA fingerprint with the one supplied by the server operator before saving.")
                        .font(.footnote)
                        .foregroundStyle(.secondary)

                    Button {
                        Task {
                            await viewModel.saveProfile()
                        }
                    } label: {
                        if viewModel.isSaving {
                            ProgressView("Saving profile")
                        } else {
                            Text("Save Profile")
                        }
                    }
                    .disabled(!viewModel.canChangeProfile)

                    if !viewModel.saveMessage.isEmpty {
                        Text(viewModel.saveMessage)
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                    }
                }

                Section("Connection Test") {
                    Button {
                        Task {
                            await viewModel.testConnection()
                        }
                    } label: {
                        if viewModel.isTesting {
                            HStack {
                                ProgressView()
                                Text("Testing connection")
                            }
                        } else {
                            Text("Test Connection")
                        }
                    }
                    .disabled(viewModel.isTesting || !viewModel.canTestConnection)

                    LabeledContent("Status", value: viewModel.connectionMessage)

                    if let checkedAt = viewModel.lastCheckedAt {
                        LabeledContent("Last checked", value: checkedAt.formatted(date: .abbreviated, time: .shortened))
                    }
                }

                Section("Trusted Device Pairing") {
                    TextField("Device name", text: $viewModel.pairingDisplayName)

                    SecureField("Pairing code", text: $viewModel.pairingCode)
                        #if os(iOS)
                        .textInputAutocapitalization(.characters)
                        #endif
                        .autocorrectionDisabled()

                    Button {
                        Task {
                            await viewModel.completePairing()
                        }
                    } label: {
                        if viewModel.isCompletingPairing {
                            HStack {
                                ProgressView()
                                Text("Completing pairing")
                            }
                        } else {
                            Text("Complete Pairing")
                        }
                    }
                    .disabled(viewModel.isCompletingPairing || !viewModel.canCompletePairing)

                    Text("Enter the code issued by the server operator.")
                        .font(.footnote)
                        .foregroundStyle(.secondary)

                    Text(viewModel.pairingMessage)
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                }

                Section("Trusted Session") {
                    if let pairedDevice = viewModel.pairedDevice {
                        LabeledContent("Paired device", value: pairedDevice.displayName)
                        LabeledContent("Device status", value: pairedDevice.status)
                        LabeledContent("Paired at", value: pairedDevice.pairedAt)
                        LabeledContent("Fingerprint", value: pairedDevice.certificateFingerprintSHA256)
                            .font(.footnote)
                    } else {
                        Text("No trusted device is paired yet.")
                            .foregroundStyle(.secondary)
                    }

                    if let session = viewModel.activeSession {
                        LabeledContent("Session ID", value: session.id)
                            .font(.footnote)
                        LabeledContent("Transport", value: ApplePlatform.sessionTransportLabel(session.transportKind))
                        if let transportAddress = session.transportAddress {
                            LabeledContent("Session address", value: transportAddress)
                        }
                        LabeledContent("Heartbeat", value: session.lastHeartbeatAt)
                        LabeledContent("Expires", value: session.expiresAt)
                    } else {
                        Text("No trusted session is active.")
                            .foregroundStyle(.secondary)
                    }

                    Button {
                        Task {
                            await viewModel.resumeTrustedSessionIfPossible(userInitiated: true)
                        }
                    } label: {
                        if viewModel.isManagingTrustedSession {
                            HStack {
                                ProgressView()
                                Text("Connecting trusted session")
                            }
                        } else {
                            Text(viewModel.activeSession == nil ? "Connect Trusted Session" : "Refresh Trusted Session")
                        }
                    }
                    .disabled(viewModel.isManagingTrustedSession || !viewModel.canReconnectTrustedSession)

                    Button("Disconnect Trusted Session", role: .destructive) {
                        Task {
                            await viewModel.disconnectTrustedSession()
                        }
                    }
                    .disabled(!viewModel.canChangeProfile || viewModel.activeSession == nil)

                    Button("Forget Paired Device", role: .destructive) {
                        showsForgetConfirmation = true
                    }
                    .disabled(!viewModel.canChangeProfile || viewModel.pairedDevice == nil)
                    .confirmationDialog("Forget the paired device in this app?", isPresented: $showsForgetConfirmation, titleVisibility: .visible) {
                        Button("Forget Device", role: .destructive) {
                            Task {
                                await viewModel.forgetPairedDevice()
                            }
                        }
                    } message: {
                        Text("This removes the device credential from this app. The server operator can revoke it on the backend.")
                    }

                    Text(viewModel.sessionMessage)
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                }

                Section("Backend Health") {
                    if let health = viewModel.healthResponse {
                        LabeledContent("API status", value: health.status)
                    } else {
                        Text("Run a connection test to load health details.")
                            .foregroundStyle(.secondary)
                    }
                }

                Section("Server Info") {
                    if let serverInfo = viewModel.serverInfoResponse {
                        LabeledContent("Application", value: serverInfo.application)
                        LabeledContent("Version", value: serverInfo.version)
                        if let count = serverInfo.itemCount {
                            LabeledContent("Items", value: String(count))
                        }
                        if let count = serverInfo.locationCount {
                            LabeledContent("Locations", value: String(count))
                        }
                        if let count = serverInfo.tripCount {
                            LabeledContent("Trips", value: String(count))
                        }
                    } else {
                        Text("Test the connection to load details from the backend.")
                            .foregroundStyle(.secondary)
                    }
                }

                Section("Guidance") {
                    Label("The Rust backend remains the source of truth.", systemImage: "externaldrive")
                    Label(ApplePlatform.backendURLHelp, systemImage: "network")
                    Label("Do not use 0.0.0.0 in the app. It is only a backend bind address, not a reachable client URL.", systemImage: "exclamationmark.triangle")
                    Label("The trusted-device certificate is stored locally in Keychain after pairing.", systemImage: "key")
                    Label("The app keeps the trusted session alive while it is active and reconnects when needed.", systemImage: "bolt.horizontal.circle")
                }
            }
            .navigationTitle("MyWardrobeHelper")
        }
    }
}
