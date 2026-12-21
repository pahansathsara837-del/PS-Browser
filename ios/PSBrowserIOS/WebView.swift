import SwiftUI
import WebKit

struct WebView: UIViewRepresentable {
    @Binding var url: URL?
    let homeTrigger: Int
    let isPrivate: Bool
    let shieldEnabled: Bool
    let onCreated: (WKWebView) -> Void

    func makeCoordinator() -> Coordinator {
        Coordinator()
    }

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
        wv.loadHTMLString(StartPage.html, baseURL: nil)
        DispatchQueue.main.async { onCreated(wv) }
        return wv
    }

    func updateUIView(_ uiView: WKWebView, context: Context) {
        if let target = url {
            if context.coordinator.lastLoadedURL != target {
                context.coordinator.lastLoadedURL = target
                uiView.load(URLRequest(url: target))
            }
        } else if context.coordinator.lastHomeTrigger != homeTrigger {
            context.coordinator.lastHomeTrigger = homeTrigger
            context.coordinator.lastLoadedURL = nil
            uiView.loadHTMLString(StartPage.html, baseURL: nil)
        }
    }

    class Coordinator {
        var lastLoadedURL: URL?
        var lastHomeTrigger = 0
    }
}
