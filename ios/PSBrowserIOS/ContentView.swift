import SwiftUI
import WebKit

struct ContentView: View {
    @State private var urlInput = ""
    @State private var currentURL: URL? = nil
    @State private var homeTrigger = 0
    @State private var isPrivate = false
    @State private var shieldEnabled = true
    @State private var webViewRef: WKWebView?

    var body: some View {
        ZStack {
            Color(red: 0.035, green: 0.035, blue: 0.059).ignoresSafeArea()
            VStack(spacing: 0) {
                HStack(spacing: 8) {
                    Button(action: { currentURL = nil; homeTrigger += 1 }) {
                        Image(systemName: "house.fill")
                    }
                    Button(action: { webViewRef?.goBack() }) {
                        Image(systemName: "chevron.left")
                    }
                    Button(action: { webViewRef?.goForward() }) {
                        Image(systemName: "chevron.right")
                    }
                    TextField("Search or enter URL...", text: $urlInput, onCommit: navigate)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .padding(.horizontal, 12)
                        .padding(.vertical, 8)
                        .background(Color.white.opacity(0.08))
                        .cornerRadius(12)
                    Button(action: { shieldEnabled.toggle() }) {
                        Image(systemName: shieldEnabled ? "shield.fill" : "shield.slash")
                            .foregroundColor(shieldEnabled ? Color(red: 0.96, green: 0.18, blue: 0.39) : .gray)
                    }
                    Button(action: { isPrivate.toggle() }) {
                        Image(systemName: isPrivate ? "eye.slash.fill" : "eye")
                            .foregroundColor(isPrivate ? .purple : .gray)
                    }
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .background(Color.black.opacity(0.45))

                WebView(
                    url: $currentURL,
                    homeTrigger: homeTrigger,
                    isPrivate: isPrivate,
                    shieldEnabled: shieldEnabled,
                    onCreated: { wv in webViewRef = wv }
                )
            }
        }
    }

    private func navigate() {
        let raw = urlInput.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !raw.isEmpty else { return }
        if raw.contains(".") && !raw.contains(" ") {
            let full = raw.hasPrefix("http") ? raw : "https://\(raw)"
            if let u = URL(string: full) { currentURL = u }
        } else if let q = raw.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed),
                  let u = URL(string: "https://www.google.com/search?q=\(q)") {
            currentURL = u
        }
    }
}
