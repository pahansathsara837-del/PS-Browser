package com.psb.browser

import android.annotation.SuppressLint
import android.app.AlertDialog
import android.app.DownloadManager
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.net.Uri
import android.os.Bundle
import android.os.Environment
import android.provider.MediaStore
import android.view.KeyEvent
import android.view.View
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.webkit.CookieManager
import android.webkit.GeolocationPermissions
import android.webkit.PermissionRequest
import android.webkit.URLUtil
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ProgressBar
import android.widget.Toast
import androidx.activity.OnBackPressedCallback
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import java.io.ByteArrayInputStream

class MainActivity : AppCompatActivity() {

    data class TabItem(
        val id: Int,
        var workspace: String,
        val isPrivate: Boolean,
        var url: String,
        var title: String,
        var blocked: Int,
        val webView: WebView
    )

    private lateinit var privacy: PrivacyEngine
    private lateinit var urlBar: EditText
    private lateinit var btnShield: Button
    private lateinit var btnTabs: Button
    private lateinit var btnMenu: Button
    private lateinit var progressBar: ProgressBar
    private lateinit var webContainer: FrameLayout
    private lateinit var wsPersonal: Button
    private lateinit var wsWork: Button
    private lateinit var wsDev: Button

    private val tabs = ArrayList<TabItem>()
    private var activeId = -1
    private var nextTabId = 1
    private var activeWorkspace = "Personal"

    private var shieldEnabled = true
    private var cleanLinks = true
    private var httpsFirst = true
    private var cosmeticFilter = true
    private var rejectCookies = true
    private var searchEngine = "google"
    private val pausedSites = HashSet<String>()
    private val httpOkHosts = HashSet<String>()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        val prefs = getSharedPreferences("psb_prefs", Context.MODE_PRIVATE)
        shieldEnabled = prefs.getBoolean("shield", true)
        cleanLinks = prefs.getBoolean("clean_links", true)
        httpsFirst = prefs.getBoolean("https_first", true)
        cosmeticFilter = prefs.getBoolean("cosmetic", true)
        rejectCookies = prefs.getBoolean("reject_cookies", true)
        searchEngine = prefs.getString("engine", "google") ?: "google"

        privacy = PrivacyEngine(this)
        RemoteConfigEngine.refreshAsync()

        urlBar = findViewById(R.id.urlBar)
        btnShield = findViewById(R.id.btnShield)
        btnTabs = findViewById(R.id.btnTabs)
        btnMenu = findViewById(R.id.btnMenu)
        progressBar = findViewById(R.id.progressBar)
        webContainer = findViewById(R.id.webContainer)
        wsPersonal = findViewById(R.id.wsPersonal)
        wsWork = findViewById(R.id.wsWork)
        wsDev = findViewById(R.id.wsDev)

        urlBar.setOnEditorActionListener { _, actionId, event ->
            if (actionId == EditorInfo.IME_ACTION_GO ||
                (event != null && event.keyCode == KeyEvent.KEYCODE_ENTER && event.action == KeyEvent.ACTION_DOWN)
            ) {
                navigateActive(urlBar.text.toString())
                hideKeyboard()
                true
            } else {
                false
            }
        }

        btnShield.setOnClickListener { togglePauseSite() }
        btnTabs.setOnClickListener { showTabsDialog() }
        btnMenu.setOnClickListener { showMenuDialog() }

        wsPersonal.setOnClickListener { switchWorkspace("Personal") }
        wsWork.setOnClickListener { switchWorkspace("Work") }
        wsDev.setOnClickListener { switchWorkspace("Dev") }

        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                val cur = activeTab()
                if (cur != null && cur.webView.canGoBack()) {
                    cur.webView.goBack()
                } else {
                    finish()
                }
            }
        })

        val initial = intent?.dataString ?: "file:///android_asset/start.html"
        openTab(initial, privateTab = false)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        intent.dataString?.let { openTab(it, privateTab = false) }
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun createWebView(tabId: Int, isPrivate: Boolean): WebView {
        val wv = WebView(this)
        wv.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            builtInZoomControls = true
            displayZoomControls = false
            useWideViewPort = true
            loadWithOverviewMode = true
            allowFileAccess = false
            allowContentAccess = false
            safeBrowsingEnabled = true
            mixedContentMode = android.webkit.WebSettings.MIXED_CONTENT_NEVER_ALLOW
            if (isPrivate) {
                cacheMode = android.webkit.WebSettings.LOAD_NO_CACHE
            }
        }
        if (isPrivate) {
            CookieManager.getInstance().setAcceptCookie(false)
        } else {
            CookieManager.getInstance().setAcceptCookie(true)
        }

        wv.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                var url = request.url.toString()
                if (!url.startsWith("http://") && !url.startsWith("https://")) {
                    return true
                }
                if (cleanLinks) {
                    privacy.cleanUrl(url)?.let { clean ->
                        url = clean
                        view.loadUrl(clean)
                        return true
                    }
                }
                val host = Uri.parse(url).host.orEmpty()
                if (httpsFirst && !httpOkHosts.contains(host)) {
                    privacy.httpsUpgrade(url)?.let { upgraded ->
                        view.loadUrl(upgraded)
                        return true
                    }
                }
                return false
            }

            override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
                if (!shieldEnabled) return null
                val tab = tabs.firstOrNull { it.id == tabId } ?: return null
                val topHost = Uri.parse(tab.url).host.orEmpty()
                if (pausedSites.contains(topHost)) return null
                val reqHost = request.url.host.orEmpty()
                if (privacy.shouldBlock(reqHost, topHost)) {
                    tab.blocked++
                    runOnUiThread { updateTopBar() }
                    return WebResourceResponse("text/plain", "utf-8", ByteArrayInputStream(ByteArray(0)))
                }
                return null
            }

            override fun onPageStarted(view: WebView, url: String, favicon: Bitmap?) {
                val tab = tabs.firstOrNull { it.id == tabId } ?: return
                tab.url = url
                tab.blocked = 0
                if (tab.id == activeId) updateTopBar()
            }

            override fun onPageFinished(view: WebView, url: String) {
                val tab = tabs.firstOrNull { it.id == tabId } ?: return
                tab.url = url
                tab.title = view.title ?: url
                val topHost = Uri.parse(url).host.orEmpty()
                if (shieldEnabled && !pausedSites.contains(topHost) && (cosmeticFilter || rejectCookies)) {
                    view.evaluateJavascript(privacy.domShieldScript(cosmeticFilter, rejectCookies), null)
                }
                if (tab.id == activeId) updateTopBar()
            }

            override fun onReceivedError(view: WebView, errorCode: Int, description: String?, failingUrl: String?) {
                if (httpsFirst && failingUrl != null && failingUrl.startsWith("https://")) {
                    val host = Uri.parse(failingUrl).host.orEmpty()
                    if (host.isNotEmpty() && !httpOkHosts.contains(host)) {
                        httpOkHosts.add(host)
                        view.loadUrl(failingUrl.replaceFirst("https://", "http://"))
                    }
                }
            }
        }

        wv.webChromeClient = object : WebChromeClient() {
            override fun onProgressChanged(view: WebView, newProgress: Int) {
                if (tabId == activeId) {
                    progressBar.progress = newProgress
                    progressBar.visibility = if (newProgress in 1..99) View.VISIBLE else View.GONE
                }
            }

            override fun onReceivedTitle(view: WebView, title: String?) {
                tabs.firstOrNull { it.id == tabId }?.title = title ?: ""
            }

            override fun onPermissionRequest(request: PermissionRequest) {
                runOnUiThread {
                    val origin = request.origin?.host ?: "This site"
                    AlertDialog.Builder(this@MainActivity)
                        .setTitle("Site Permission")
                        .setMessage("$origin wants to use camera/microphone.")
                        .setPositiveButton("Allow") { _, _ -> request.grant(request.resources) }
                        .setNegativeButton("Deny") { _, _ -> request.deny() }
                        .show()
                }
            }

            override fun onGeolocationPermissionsShowPrompt(
                origin: String,
                callback: GeolocationPermissions.Callback
            ) {
                AlertDialog.Builder(this@MainActivity)
                    .setTitle("Location Permission")
                    .setMessage("$origin wants to access your location.")
                    .setPositiveButton("Allow") { _, _ -> callback.invoke(origin, true, false) }
                    .setNegativeButton("Deny") { _, _ -> callback.invoke(origin, false, false) }
                    .show()
            }
        }

        wv.setDownloadListener { url, userAgent, contentDisposition, mimetype, _ ->
            val req = DownloadManager.Request(Uri.parse(url))
            val filename = URLUtil.guessFileName(url, contentDisposition, mimetype)
            req.setTitle(filename)
            req.setDescription("Downloading with PS Browser")
            req.addRequestHeader("User-Agent", userAgent)
            req.setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
            req.setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, filename)
            val dm = getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager
            dm.enqueue(req)
            Toast.makeText(this, "Downloading $filename", Toast.LENGTH_SHORT).show()
        }

        return wv
    }

    private fun openTab(rawUrl: String, privateTab: Boolean) {
        val id = nextTabId++
        val url = privacy.resolveInput(rawUrl, searchEngine)
        val wv = createWebView(id, privateTab)
        val tab = TabItem(id, activeWorkspace, privateTab, url, url, 0, wv)
        tabs.add(tab)
        selectTab(id)
        wv.loadUrl(url)
    }

    private fun selectTab(id: Int) {
        val tab = tabs.firstOrNull { it.id == id } ?: return
        activeId = id
        if (tab.isPrivate) {
            window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        } else {
            window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
        }
        webContainer.removeAllViews()
        webContainer.addView(tab.webView)
        updateTopBar()
    }

    private fun closeTab(id: Int) {
        val idx = tabs.indexOfFirst { it.id == id }
        if (idx < 0) return
        val removed = tabs.removeAt(idx)
        removed.webView.destroy()
        val wsTabs = tabs.filter { it.workspace == activeWorkspace }
        if (wsTabs.isEmpty()) {
            openTab("file:///android_asset/start.html", privateTab = false)
        } else if (activeId == id) {
            selectTab(wsTabs.last().id)
        } else {
            updateTopBar()
        }
    }

    private fun switchWorkspace(name: String) {
        activeWorkspace = name
        val accent = ContextCompat.getColor(this, R.color.psb_accent)
        val muted = ContextCompat.getColor(this, R.color.psb_muted)
        wsPersonal.setTextColor(if (name == "Personal") accent else muted)
        wsWork.setTextColor(if (name == "Work") accent else muted)
        wsDev.setTextColor(if (name == "Dev") accent else muted)
        val wsTabs = tabs.filter { it.workspace == activeWorkspace }
        if (wsTabs.isEmpty()) {
            openTab("file:///android_asset/start.html", privateTab = false)
        } else {
            selectTab(wsTabs.last().id)
        }
    }

    private fun activeTab(): TabItem? = tabs.firstOrNull { it.id == activeId }

    private fun navigateActive(input: String) {
        val url = privacy.resolveInput(input, searchEngine)
        val cur = activeTab()
        if (cur == null) openTab(url, false) else cur.webView.loadUrl(url)
    }

    private fun updateTopBar() {
        val tab = activeTab()
        if (tab != null && !urlBar.hasFocus()) {
            urlBar.setText(if (tab.url.startsWith("file:///android_asset/")) "" else tab.url)
        }
        val wsCount = tabs.count { it.workspace == activeWorkspace }
        btnTabs.text = wsCount.toString()
        val host = tab?.url?.let { Uri.parse(it).host.orEmpty() } ?: ""
        val paused = pausedSites.contains(host)
        btnShield.text = if (!shieldEnabled || paused) "Off" else (tab?.blocked ?: 0).toString()
        btnShield.setTextColor(
            ContextCompat.getColor(
                this,
                if (!shieldEnabled || paused) R.color.psb_muted else R.color.psb_accent
            )
        )
    }

    private fun togglePauseSite() {
        val tab = activeTab() ?: return
        val host = Uri.parse(tab.url).host.orEmpty()
        if (host.isEmpty()) return
        if (pausedSites.contains(host)) {
            pausedSites.remove(host)
            Toast.makeText(this, "Shield ON for $host", Toast.LENGTH_SHORT).show()
        } else {
            pausedSites.add(host)
            Toast.makeText(this, "Shield paused for $host", Toast.LENGTH_SHORT).show()
        }
        tab.webView.reload()
        updateTopBar()
    }

    private fun showTabsDialog() {
        val wsTabs = tabs.filter { it.workspace == activeWorkspace }
        val labels = wsTabs.map {
            val prefix = if (it.isPrivate) "[Private] " else ""
            "$prefix${it.title.ifBlank { it.url }}"
        }.toTypedArray()
        AlertDialog.Builder(this)
            .setTitle("$activeWorkspace Tabs (${wsTabs.size})")
            .setItems(labels) { _, which -> selectTab(wsTabs[which].id) }
            .setPositiveButton("New Tab") { _, _ -> openTab("file:///android_asset/start.html", false) }
            .setNeutralButton("Private Tab") { _, _ -> openTab("https://duckduckgo.com", true) }
            .setNegativeButton("Close Current") { _, _ -> activeTab()?.let { closeTab(it.id) } }
            .show()
    }

    private fun showMenuDialog() {
        val opts = arrayOf(
            "Reload",
            "Forward",
            "Capture Screenshot",
            "Downloads",
            "Settings"
        )
        AlertDialog.Builder(this)
            .setTitle("PS Browser")
            .setItems(opts) { _, which ->
                when (which) {
                    0 -> activeTab()?.webView?.reload()
                    1 -> activeTab()?.webView?.let { if (it.canGoForward()) it.goForward() }
                    2 -> captureScreenshot()
                    3 -> startActivity(Intent(DownloadManager.ACTION_VIEW_DOWNLOADS))
                    4 -> showSettingsDialog()
                }
            }
            .show()
    }

    private fun captureScreenshot() {
        val wv = activeTab()?.webView ?: return
        if (wv.width <= 0 || wv.height <= 0) return
        val bmp = Bitmap.createBitmap(wv.width, wv.height, Bitmap.Config.ARGB_8888)
        wv.draw(Canvas(bmp))
        val name = "psb-${System.currentTimeMillis()}.png"
        val values = ContentValues().apply {
            put(MediaStore.Images.Media.DISPLAY_NAME, name)
            put(MediaStore.Images.Media.MIME_TYPE, "image/png")
            put(MediaStore.Images.Media.RELATIVE_PATH, Environment.DIRECTORY_PICTURES + "/PSBrowser")
        }
        val uri = contentResolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values)
        if (uri != null) {
            contentResolver.openOutputStream(uri)?.use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
            Toast.makeText(this, "Screenshot saved to Pictures/PSBrowser", Toast.LENGTH_SHORT).show()
        }
    }

    private fun showSettingsDialog() {
        val items = arrayOf(
            "Shield (Ad & Tracker Blocker)",
            "Clean Tracking Links",
            "HTTPS-First",
            "Hide Ad Elements (Cosmetic)",
            "Auto-Reject Cookie Banners"
        )
        val checked = booleanArrayOf(shieldEnabled, cleanLinks, httpsFirst, cosmeticFilter, rejectCookies)
        AlertDialog.Builder(this)
            .setTitle("PS Browser Settings")
            .setMultiChoiceItems(items, checked) { _, which, isChecked ->
                when (which) {
                    0 -> shieldEnabled = isChecked
                    1 -> cleanLinks = isChecked
                    2 -> httpsFirst = isChecked
                    3 -> cosmeticFilter = isChecked
                    4 -> rejectCookies = isChecked
                }
            }
            .setPositiveButton("Save") { _, _ ->
                getSharedPreferences("psb_prefs", Context.MODE_PRIVATE).edit()
                    .putBoolean("shield", shieldEnabled)
                    .putBoolean("clean_links", cleanLinks)
                    .putBoolean("https_first", httpsFirst)
                    .putBoolean("cosmetic", cosmeticFilter)
                    .putBoolean("reject_cookies", rejectCookies)
                    .apply()
                updateTopBar()
            }
            .show()
    }

    private fun hideKeyboard() {
        val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
        imm.hideSoftInputFromWindow(urlBar.windowToken, 0)
    }
}
