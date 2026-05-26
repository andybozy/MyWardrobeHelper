import SwiftUI

struct ConnectionView: View {
    @Environment(\.scenePhase) private var scenePhase
    @ObservedObject var viewModel: ConnectionViewModel

    var body: some View {
        NavigationStack {
            Form {
                Section("Backend Profile") {
                    TextField("Profile name", text: $viewModel.profile.displayName)
                    TextField("http://192.168.1.10:8787", text: $viewModel.profile.baseURLString)
                        .autocorrectionDisabled()

                    Button("Save Profile") {
                        viewModel.saveProfile()
                    }

                    Text(viewModel.saveMessage)
                        .font(.footnote)
                        .foregroundStyle(.secondary)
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
                    TextField("Andrea's iPhone", text: $viewModel.pairingDisplayName)

                    TextField("Pairing code", text: $viewModel.pairingCode)
                        .textInputAutocapitalization(.characters)
                        .autocorrectionDisabled()

                    Button {
                        Task {
                            await viewModel.requestPairingApproval()
                        }
                    } label: {
                        if viewModel.isRequestingPairingApproval {
                            HStack {
                                ProgressView()
                                Text("Requesting pairing code")
                            }
                        } else {
                            Text("Request Pairing Code")
                        }
                    }
                    .disabled(viewModel.isRequestingPairingApproval || !viewModel.canTestConnection)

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

                    if let approval = viewModel.latestApproval {
                        LabeledContent("Issued code") {
                            Text(approval.pairingCode)
                                .monospaced()
                        }
                        LabeledContent("Approval status", value: approval.status)
                        LabeledContent("Expires", value: approval.expiresAt)
                    }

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
                        LabeledContent("Transport", value: session.transportKind)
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
                    .disabled(viewModel.activeSession == nil)

                    Button("Forget Paired Device", role: .destructive) {
                        Task {
                            await viewModel.forgetPairedDevice()
                        }
                    }
                    .disabled(viewModel.pairedDevice == nil)

                    Text(viewModel.sessionMessage)
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                }

                Section("Backend Health") {
                    if let health = viewModel.healthResponse {
                        LabeledContent("API status", value: health.status)
                        LabeledContent("Items", value: "\(health.itemCount)")
                        LabeledContent("Locations", value: "\(health.locationCount)")
                        LabeledContent("Trips", value: "\(health.tripCount)")
                    } else {
                        Text("Run a connection test to load health details.")
                            .foregroundStyle(.secondary)
                    }
                }

                Section("Server Info") {
                    if let serverInfo = viewModel.serverInfoResponse {
                        LabeledContent("Application", value: serverInfo.application)
                        LabeledContent("Version", value: serverInfo.version)
                        LabeledContent("Bind URL", value: serverInfo.bindURL)
                        LabeledContent("Local URL", value: serverInfo.localURL)
                        if let lanURL = serverInfo.lanURL {
                            LabeledContent("LAN URL", value: lanURL)
                        }
                        LabeledContent("Data directory", value: serverInfo.dataDirectory)
                    } else {
                        Text("The iOS app is a client. It reads details from the backend after a successful test.")
                            .foregroundStyle(.secondary)
                    }
                }

                Section("Guidance") {
                    Label("The Rust backend remains the source of truth.", systemImage: "externaldrive")
                    Label("Use a LAN URL such as http://192.168.1.10:8787 on a physical device.", systemImage: "network")
                    Label("Use 127.0.0.1 only when the app runs on the same Mac, not on an iPhone or iPad.", systemImage: "info.circle")
                    Label("Do not use 0.0.0.0 in the app. It is only a backend bind address, not a reachable client URL.", systemImage: "exclamationmark.triangle")
                    Label("The trusted-device certificate is stored locally in Keychain after pairing.", systemImage: "key")
                    Label("The app keeps the trusted session alive while it is active and reconnects when needed.", systemImage: "bolt.horizontal.circle")
                }
            }
            .navigationTitle("MyWardrobeHelper")
            .task(id: viewModel.profile.baseURLString) {
                await viewModel.handleAppDidBecomeActive()
            }
            .onChange(of: scenePhase) { _, newPhase in
                switch newPhase {
                case .active:
                    Task {
                        await viewModel.handleAppDidBecomeActive()
                    }
                case .background, .inactive:
                    viewModel.suspendTrustedSessionHeartbeat()
                @unknown default:
                    break
                }
            }
        }
    }
}
