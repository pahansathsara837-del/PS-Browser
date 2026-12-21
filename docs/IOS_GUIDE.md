# PS Browser for iPhone (100% Free Options)

## Option 1: Instant iPhone Web App (PWA) — Zero Mac Needed
1. Open Safari on your iPhone and go to:
   `https://ps-browser-admin.pages.dev/ios/`
2. Tap **Share** -> **Add to Home Screen**.
3. Launch **PS Browser** from your Home Screen with full-screen Aurora UI, Speed Dial, Quick Notes, and jsDelivr live theme sync.

## Option 2: Native Swift iPhone App (`.ipa`) — Free Sideload via SideStore / AltStore
The native SwiftUI + `WKWebView` + `WKContentRuleListStore` project is in `ios/`:
1. Build an unsigned `.ipa` on any Mac or GitHub Actions `macos-latest` runner using XcodeGen:
   ```bash
   cd ios
   brew install xcodegen
   xcodegen generate
   xcodebuild -project PSBrowserIOS.xcodeproj -scheme PSBrowserIOS -configuration Release -sdk iphoneos CODE_SIGNING_ALLOWED=NO build
   ```
2. Package `Payload/PSBrowserIOS.app` into `PSBrowser.ipa` and install it free on your iPhone using **SideStore** or **AltStore** (no \$99 Apple Developer account required).
