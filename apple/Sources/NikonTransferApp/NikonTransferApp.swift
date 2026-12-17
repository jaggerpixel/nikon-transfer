import SwiftUI

@main
struct NikonTransferMacApp: App {
    var body: some Scene {
        WindowGroup("尼康无线传图 Studio") {
            ContentView()
                .frame(minWidth: 1120, minHeight: 700)
                .ignoresSafeArea(.container, edges: .top)
        }
        .windowStyle(.hiddenTitleBar)
        .defaultSize(width: 1360, height: 840)
    }
}
