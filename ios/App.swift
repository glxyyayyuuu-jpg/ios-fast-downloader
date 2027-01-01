import SwiftUI

@main
struct PDApp: App {
    var body: some Scene { WindowGroup { ContentView() } }
}

struct ContentView: View {
    @State private var url = ""
    @State private var parts = 8
    @State private var done: UInt64 = 0
    @State private var total: UInt64 = 0
    @State private var state: UInt8 = 0
    let timer = Timer.publish(every: 0.3, on: .main, in: .common).autoconnect()

    var body: some View {
        NavigationView {
            Form {
                TextField("https://... file link", text: $url)
                    .keyboardType(.URL).autocapitalization(.none).disableAutocorrection(true)
                Stepper("Parts: \(parts)", value: $parts, in: 1...50)
                Button("Download", action: start).disabled(state == 1 || url.isEmpty)
                if total > 0 { ProgressView(value: Double(min(done, total)), total: Double(total)) }
                Text(status)
            }
            .navigationTitle("Parallel Downloader")
        }
        .onReceive(timer) { _ in
            done = pd_done(); total = pd_total(); state = pd_state()
            UIApplication.shared.isIdleTimerDisabled = state == 1
        }
    }

    var status: String {
        let mb = String(format: "%.1f MB", Double(done) / 1_048_576)
        switch state {
        case 1: return "Downloading: \(mb)"
        case 2: return "Ho gaya! Files app me dekhein (\(mb))"
        case 3: return "Error: link ya internet check karein"
        default: return "Ready"
        }
    }

    func start() {
        let link = url.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let u = URL(string: link) else { return }
        let name = ["", "/"].contains(u.lastPathComponent) ? "download.bin" : u.lastPathComponent
        let docs = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
        state = 1
        pd_start(link, docs.appendingPathComponent(name).path, UInt32(parts))
    }
}
