import SwiftUI
import WebKit

struct WebView: UIViewRepresentable {
    @Binding var url: URL
    let isPrivate: Bool
    let shieldEnabled: Bool
    let onCreated: (WKWebView) -> Void

    func makeUIView(context: Context) -> WKWebView {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = isPrivate ? .nonPersistent() : .default()
        config.allowsInlineMediaPlayback = true

        let wv = WKWebView(frame: .zero, configuration: config)
        wv.isOpaque = false
        wv.backgroundColor = UIColor(red: 0.035, green: 0.035, blue: 0.059, alpha: 1)
        if shieldEnabled {
            PrivacyBlocker.apply(to: wv.configuration.userContentController)
        }
        wv.load(URLRequest(url: url))
        DispatchQueue.main.async { onCreated(wv) }
        return wv
    }

    func updateUIView(_ uiView: WKWebView, context: Context) {
        if uiView.url != url {
            uiView.load(URLRequest(url: url))
        }
    }
}
