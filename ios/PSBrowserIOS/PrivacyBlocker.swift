import WebKit

enum PrivacyBlocker {
    private static let rulesJSON = """
    [
      {"trigger":{"url-filter":".*doubleclick\\\\.net.*"},"action":{"type":"block"}},
      {"trigger":{"url-filter":".*googlesyndication\\\\.com.*"},"action":{"type":"block"}},
      {"trigger":{"url-filter":".*google-analytics\\\\.com.*"},"action":{"type":"block"}},
      {"trigger":{"url-filter":".*googletagmanager\\\\.com.*"},"action":{"type":"block"}},
      {"trigger":{"url-filter":".*connect\\\\.facebook\\\\.net.*"},"action":{"type":"block"}}
    ]
    """

    static func apply(to controller: WKUserContentController) {
        WKContentRuleListStore.default().compileContentRuleList(
            forIdentifier: "psb-ios-shield",
            encodedContentRuleList: rulesJSON
        ) { list, _ in
            if let list = list {
                controller.add(list)
            }
        }
    }
}
