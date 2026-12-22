package com.psb.browser

import android.Manifest
import android.annotation.SuppressLint
import android.app.AlertDialog
import android.app.DownloadManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.net.Uri
import android.os.Bundle
import android.os.Environment
import android.provider.MediaStore
import android.text.Editable
import android.text.TextWatcher
import android.util.TypedValue
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.webkit.CookieManager
import android.webkit.GeolocationPermissions
import android.webkit.PermissionRequest
import android.webkit.URLUtil
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebStorage
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import androidx.activity.OnBackPressedCallback
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.appcompat.widget.SwitchCompat
import androidx.core.content.ContextCompat
import com.google.android.material.bottomsheet.BottomSheetDialog
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayInputStream

class MainActivity : AppCompatActivity() {

    data class TabItem(
        val id: Int,
        val isPrivate: Boolean,
        var url: String,
        var title: String,
        var blocked: Int,
        var desktop: Boolean,
        val webView: WebView
    )

    private companion object {
        const val START = "file:///android_asset/start.html"
        const val DESKTOP_UA =
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36"
        val ENGINES = linkedMapOf(
            "google" to "Google",
            "duckduckgo" to "DuckDuckGo",
            "brave" to "Brave",
            "startpage" to "Startpage",
            "bing" to "Bing"
        )
    }

    private lateinit var privacy: PrivacyEngine
    private lateinit var urlBar: EditText
    private lateinit var imgShield: ImageView
    private lateinit var txtBlocked: TextView
    private lateinit var txtTabs: TextView
    private lateinit var btnReload: ImageButton
    private lateinit var btnBack: ImageButton
    private lateinit var btnForward: ImageButton
    private lateinit var progressBar: ProgressBar
    private lateinit var webContainer: FrameLayout

    private val tabs = ArrayList<TabItem>()
    private var activeId = -1
    private var nextTabId = 1

    private var shieldEnabled = true
    private var cleanLinks = true
    private var httpsFirst = true
    private var cosmeticFilter = true
    private var rejectCookies = true
    private var searchEngine = "google"
    private val pausedSites = HashSet<String>()
    private val httpOkHosts = HashSet<String>()

    private var customView: View? = null
    private var customViewCallback: WebChromeClient.CustomViewCallback? = null
    private var fileCallback: ValueCallback<Array<Uri>>? = null
    private var pendingPermission: (() -> Unit)? = null

    private val prefs by lazy { getSharedPreferences("psb_prefs", Context.MODE_PRIVATE) }

    private val fileChooser =
        registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { res ->
            val data = res.data
            val uris: Array<Uri>? = when {
                res.resultCode != RESULT_OK -> null
                data?.clipData != null -> {
                    val c = data.clipData!!
                    Array(c.itemCount) { c.getItemAt(it).uri }
                }
                data?.data != null -> arrayOf(data.data!!)
                else -> null
            }
            fileCallback?.onReceiveValue(uris)
            fileCallback = null
        }

    private val permissionLauncher =
        registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
            pendingPermission?.invoke()
            pendingPermission = null
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        shieldEnabled = prefs.getBoolean("shield", true)
        cleanLinks = prefs.getBoolean("clean_links", true)
        httpsFirst = prefs.getBoolean("https_first", true)
        cosmeticFilter = prefs.getBoolean("cosmetic", true)
        rejectCookies = prefs.getBoolean("reject_cookies", true)
        searchEngine = prefs.getString("engine", "google") ?: "google"

        privacy = PrivacyEngine(this)

        urlBar = findViewById(R.id.urlBar)
        imgShield = findViewById(R.id.imgShield)
        txtBlocked = findViewById(R.id.txtBlocked)
        txtTabs = findViewById(R.id.txtTabs)
        btnReload = findViewById(R.id.btnReload)
        btnBack = findViewById(R.id.btnBack)
        btnForward = findViewById(R.id.btnForward)
        progressBar = findViewById(R.id.progressBar)
        webContainer = findViewById(R.id.webContainer)

        urlBar.setOnEditorActionListener { _, actionId, event ->
            if (actionId == EditorInfo.IME_ACTION_GO ||
                (event != null && event.keyCode == KeyEvent.KEYCODE_ENTER && event.action == KeyEvent.ACTION_DOWN)
            ) {
                navigateActive(urlBar.text.toString())
                urlBar.clearFocus()
                hideKeyboard()
                true
            } else {
                false
            }
        }
        urlBar.setOnFocusChangeListener { _, focused ->
            if (!focused) updateTopBar()
        }

        findViewById<View>(R.id.btnShield).setOnClickListener { showShieldSheet() }
        btnReload.setOnClickListener {
            val wv = activeTab()?.webView ?: return@setOnClickListener
            if (progressBar.visibility == View.VISIBLE) wv.stopLoading() else wv.reload()
        }
        btnBack.setOnClickListener { goBack() }
        btnForward.setOnClickListener { activeTab()?.webView?.let { if (it.canGoForward()) it.goForward() } }
        findViewById<View>(R.id.btnHome).setOnClickListener { navigateActive(START) }
        findViewById<View>(R.id.btnTabs).setOnClickListener { showTabsSheet() }
        findViewById<View>(R.id.btnMenu).setOnClickListener { showMenuSheet() }

        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                if (customView != null) {
                    hideCustomView()
                    return
                }
                val cur = activeTab()
                when {
                    cur != null && cur.webView.canGoBack() -> cur.webView.goBack()
                    cur != null && tabs.size > 1 -> closeTab(cur.id)
                    else -> finish()
                }
            }
        })

        openTab(intent?.dataString ?: START, privateTab = false)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        intent.dataString?.let { openTab(it, privateTab = false) }
    }

    override fun onPause() {
        super.onPause()
        activeTab()?.webView?.onPause()
    }

    override fun onResume() {
        super.onResume()
        activeTab()?.webView?.onResume()
    }

    override fun onDestroy() {
        for (t in tabs) t.webView.destroy()
        tabs.clear()
        super.onDestroy()
    }

    // ---------------------------------------------------------------- web views

    @SuppressLint("SetJavaScriptEnabled")
    private fun createWebView(tabId: Int, isPrivate: Boolean): WebView {
        val wv = WebView(this)
        wv.setBackgroundColor(ContextCompat.getColor(this, R.color.psb_bg))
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
            mediaPlaybackRequiresUserGesture = true
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
            cacheMode = if (isPrivate) WebSettings.LOAD_NO_CACHE else WebSettings.LOAD_DEFAULT
        }
        // Third-party cookies are off everywhere: that alone removes most cross-site tracking.
        CookieManager.getInstance().setAcceptThirdPartyCookies(wv, false)

        wv.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                var url = request.url.toString()
                if (!url.startsWith("http://") && !url.startsWith("https://")) {
                    if (url.startsWith("file:///android_asset/")) return false
                    // mailto:, tel:, intent links and so on go to the app that handles them.
                    if (request.hasGesture()) {
                        try {
                            startActivity(Intent(Intent.ACTION_VIEW, request.url))
                        } catch (_: Exception) {
                            Toast.makeText(this@MainActivity, "No app can open this link", Toast.LENGTH_SHORT).show()
                        }
                    }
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
                    if (tab.id == activeId) runOnUiThread { updateTopBar() }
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

            override fun onReceivedError(view: WebView, request: WebResourceRequest, error: android.webkit.WebResourceError) {
                if (!request.isForMainFrame) return
                val failing = request.url.toString()
                if (httpsFirst && failing.startsWith("https://")) {
                    val host = request.url.host.orEmpty()
                    if (host.isNotEmpty() && !httpOkHosts.contains(host)) {
                        httpOkHosts.add(host)
                        view.loadUrl(failing.replaceFirst("https://", "http://"))
                    }
                }
            }
        }

        wv.webChromeClient = object : WebChromeClient() {
            override fun onProgressChanged(view: WebView, newProgress: Int) {
                if (tabId == activeId) {
                    progressBar.progress = newProgress
                    progressBar.visibility = if (newProgress in 1..99) View.VISIBLE else View.INVISIBLE
                    btnReload.setImageResource(if (newProgress in 1..99) R.drawable.ic_close else R.drawable.ic_reload)
                }
            }

            override fun onReceivedTitle(view: WebView, title: String?) {
                tabs.firstOrNull { it.id == tabId }?.title = title ?: ""
            }

            override fun onShowCustomView(view: View, callback: CustomViewCallback) {
                if (customView != null) {
                    callback.onCustomViewHidden()
                    return
                }
                customView = view
                customViewCallback = callback
                (window.decorView as FrameLayout).addView(
                    view,
                    FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
                )
                window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                window.decorView.systemUiVisibility = (View.SYSTEM_UI_FLAG_FULLSCREEN
                        or View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                        or View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY)
            }

            override fun onHideCustomView() = hideCustomView()

            override fun onShowFileChooser(
                webView: WebView,
                filePathCallback: ValueCallback<Array<Uri>>,
                fileChooserParams: FileChooserParams
            ): Boolean {
                fileCallback?.onReceiveValue(null)
                fileCallback = filePathCallback
                return try {
                    fileChooser.launch(fileChooserParams.createIntent())
                    true
                } catch (_: Exception) {
                    fileCallback = null
                    false
                }
            }

            override fun onPermissionRequest(request: PermissionRequest) {
                runOnUiThread {
                    val origin = request.origin?.host ?: "This site"
                    val wantsCamera = request.resources.contains(PermissionRequest.RESOURCE_VIDEO_CAPTURE)
                    val wantsMic = request.resources.contains(PermissionRequest.RESOURCE_AUDIO_CAPTURE)
                    val what = listOfNotNull(if (wantsCamera) "camera" else null, if (wantsMic) "microphone" else null)
                        .joinToString(" and ").ifEmpty { "a protected resource" }
                    AlertDialog.Builder(this@MainActivity)
                        .setTitle("Allow $origin?")
                        .setMessage("$origin wants to use your $what.")
                        .setPositiveButton("Allow") { _, _ ->
                            val need = ArrayList<String>()
                            if (wantsCamera) need.add(Manifest.permission.CAMERA)
                            if (wantsMic) need.add(Manifest.permission.RECORD_AUDIO)
                            val missing = need.filter {
                                ContextCompat.checkSelfPermission(this@MainActivity, it) != PackageManager.PERMISSION_GRANTED
                            }
                            if (missing.isEmpty()) {
                                request.grant(request.resources)
                            } else {
                                pendingPermission = {
                                    val ok = need.all {
                                        ContextCompat.checkSelfPermission(this@MainActivity, it) == PackageManager.PERMISSION_GRANTED
                                    }
                                    if (ok) request.grant(request.resources) else request.deny()
                                }
                                permissionLauncher.launch(missing.toTypedArray())
                            }
                        }
                        .setNegativeButton("Block") { _, _ -> request.deny() }
                        .setOnCancelListener { request.deny() }
                        .show()
                }
            }

            override fun onGeolocationPermissionsShowPrompt(origin: String, callback: GeolocationPermissions.Callback) {
                val host = Uri.parse(origin).host ?: origin
                AlertDialog.Builder(this@MainActivity)
                    .setTitle("Share your location?")
                    .setMessage("$host wants to know where you are.")
                    .setPositiveButton("Allow") { _, _ ->
                        if (ContextCompat.checkSelfPermission(this@MainActivity, Manifest.permission.ACCESS_FINE_LOCATION)
                            == PackageManager.PERMISSION_GRANTED
                        ) {
                            callback.invoke(origin, true, false)
                        } else {
                            pendingPermission = {
                                val ok = ContextCompat.checkSelfPermission(
                                    this@MainActivity, Manifest.permission.ACCESS_FINE_LOCATION
                                ) == PackageManager.PERMISSION_GRANTED
                                callback.invoke(origin, ok, false)
                            }
                            permissionLauncher.launch(arrayOf(Manifest.permission.ACCESS_FINE_LOCATION))
                        }
                    }
                    .setNegativeButton("Block") { _, _ -> callback.invoke(origin, false, false) }
                    .setOnCancelListener { callback.invoke(origin, false, false) }
                    .show()
            }
        }

        wv.setDownloadListener { url, userAgent, contentDisposition, mimetype, _ ->
            try {
                val req = DownloadManager.Request(Uri.parse(url))
                val filename = URLUtil.guessFileName(url, contentDisposition, mimetype)
                req.setTitle(filename)
                req.setDescription("Downloading with PS Browser")
                req.addRequestHeader("User-Agent", userAgent)
                CookieManager.getInstance().getCookie(url)?.let { req.addRequestHeader("Cookie", it) }
                req.setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
                req.setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, filename)
                val dm = getSystemService(Context.DOWNLOAD_SERVICE) as DownloadManager
                dm.enqueue(req)
                toast("Downloading $filename")
            } catch (_: Exception) {
                toast("Could not start the download")
            }
        }

        return wv
    }

    private fun hideCustomView() {
        val v = customView ?: return
        (window.decorView as FrameLayout).removeView(v)
        customView = null
        customViewCallback?.onCustomViewHidden()
        customViewCallback = null
        window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        window.decorView.systemUiVisibility = View.SYSTEM_UI_FLAG_VISIBLE
    }

    // ---------------------------------------------------------------- tabs

    private fun openTab(rawUrl: String, privateTab: Boolean) {
        val id = nextTabId++
        val url = privacy.resolveInput(rawUrl, searchEngine)
        val wv = createWebView(id, privateTab)
        val tab = TabItem(id, privateTab, url, url, 0, false, wv)
        tabs.add(tab)
        selectTab(id)
        wv.loadUrl(url)
    }

    private fun selectTab(id: Int) {
        val tab = tabs.firstOrNull { it.id == id } ?: return
        activeTab()?.webView?.onPause()
        activeId = id
        if (tab.isPrivate) {
            window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        } else {
            window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
        }
        // Cookies are process-wide on Android, so private tabs switch them off while they are in front.
        CookieManager.getInstance().setAcceptCookie(!tab.isPrivate)
        webContainer.removeAllViews()
        webContainer.addView(tab.webView)
        tab.webView.onResume()
        progressBar.visibility = View.INVISIBLE
        btnReload.setImageResource(R.drawable.ic_reload)
        updateTopBar()
    }

    private fun closeTab(id: Int) {
        val idx = tabs.indexOfFirst { it.id == id }
        if (idx < 0) return
        val removed = tabs.removeAt(idx)
        webContainer.removeView(removed.webView)
        removed.webView.destroy()
        if (tabs.isEmpty()) {
            openTab(START, privateTab = false)
        } else if (activeId == id) {
            selectTab(tabs[(idx - 1).coerceAtLeast(0)].id)
        } else {
            updateTopBar()
        }
    }

    private fun activeTab(): TabItem? = tabs.firstOrNull { it.id == activeId }

    private fun goBack() {
        val cur = activeTab() ?: return
        if (cur.webView.canGoBack()) cur.webView.goBack()
    }

    private fun navigateActive(input: String) {
        val url = privacy.resolveInput(input, searchEngine)
        val cur = activeTab()
        if (cur == null) openTab(url, false) else cur.webView.loadUrl(url)
    }

    private fun isStart(url: String) = url.startsWith("file:///android_asset/")

    private fun updateTopBar() {
        val tab = activeTab()
        if (tab != null && !urlBar.hasFocus()) {
            urlBar.setText(if (isStart(tab.url)) "" else displayUrl(tab.url))
        }
        txtTabs.text = if (tabs.size > 99) ":D" else tabs.size.toString()
        btnBack.alpha = if (tab?.webView?.canGoBack() == true) 1f else .35f
        btnForward.alpha = if (tab?.webView?.canGoForward() == true) 1f else .35f
        val host = tab?.url?.let { Uri.parse(it).host.orEmpty() } ?: ""
        val paused = pausedSites.contains(host)
        val off = !shieldEnabled || paused
        imgShield.setColorFilter(
            ContextCompat.getColor(this, if (off) R.color.psb_muted else R.color.psb_accent)
        )
        val blocked = tab?.blocked ?: 0
        txtBlocked.visibility = if (!off && blocked > 0) View.VISIBLE else View.GONE
        txtBlocked.text = if (blocked > 99) "99+" else blocked.toString()
        urlBar.hint = if (tab?.isPrivate == true) "Private tab. Search or enter address" else "Search or enter address"
    }

    private fun displayUrl(url: String): String =
        url.removePrefix("https://").removePrefix("http://").removePrefix("www.").trimEnd('/')

    // ---------------------------------------------------------------- bookmarks

    private fun bookmarks(): JSONArray = try {
        JSONArray(prefs.getString("bookmarks", "[]"))
    } catch (_: Exception) {
        JSONArray()
    }

    private fun saveBookmarks(a: JSONArray) = prefs.edit().putString("bookmarks", a.toString()).apply()

    private fun isBookmarked(url: String): Boolean {
        val a = bookmarks()
        for (i in 0 until a.length()) if (a.getJSONObject(i).optString("u") == url) return true
        return false
    }

    private fun toggleBookmark() {
        val tab = activeTab() ?: return
        if (isStart(tab.url) || tab.isPrivate) return toast("This page can't be bookmarked")
        val a = bookmarks()
        val out = JSONArray()
        var removed = false
        for (i in 0 until a.length()) {
            val o = a.getJSONObject(i)
            if (o.optString("u") == tab.url) removed = true else out.put(o)
        }
        if (!removed) out.put(JSONObject().put("t", tab.title.ifBlank { tab.url }).put("u", tab.url))
        saveBookmarks(out)
        toast(if (removed) "Bookmark removed" else "Bookmarked")
    }

    // ---------------------------------------------------------------- sheets

    private fun dp(v: Int): Int = TypedValue.applyDimension(
        TypedValue.COMPLEX_UNIT_DIP, v.toFloat(), resources.displayMetrics
    ).toInt()

    private fun sheet(title: String, build: (LinearLayout, BottomSheetDialog) -> Unit): BottomSheetDialog {
        val dialog = BottomSheetDialog(this)
        val col = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundResource(R.drawable.bg_sheet)
            setPadding(dp(16), dp(12), dp(16), dp(20))
        }
        val grip = View(this).apply {
            setBackgroundColor(ContextCompat.getColor(this@MainActivity, R.color.psb_hairline))
        }
        col.addView(grip, LinearLayout.LayoutParams(dp(36), dp(4)).apply {
            gravity = Gravity.CENTER_HORIZONTAL
            bottomMargin = dp(12)
        })
        col.addView(TextView(this).apply {
            text = title
            setTextColor(ContextCompat.getColor(this@MainActivity, R.color.psb_text))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 18f)
            setTypeface(typeface, android.graphics.Typeface.BOLD)
            setPadding(dp(4), 0, dp(4), dp(8))
        })
        build(col, dialog)
        val scroll = ScrollView(this).apply {
            setBackgroundResource(R.drawable.bg_sheet)
            addView(col)
        }
        dialog.setContentView(scroll)
        dialog.window?.setBackgroundDrawable(android.graphics.drawable.ColorDrawable(Color.TRANSPARENT))
        dialog.show()
        return dialog
    }

    private fun row(parent: LinearLayout, label: String, sub: String? = null, onClick: () -> Unit): View {
        val v = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundResource(R.drawable.bg_row)
            isClickable = true
            isFocusable = true
            setPadding(dp(12), dp(12), dp(12), dp(12))
            setOnClickListener { onClick() }
        }
        v.addView(TextView(this).apply {
            text = label
            setTextColor(ContextCompat.getColor(this@MainActivity, R.color.psb_text))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
            maxLines = 1
            ellipsize = android.text.TextUtils.TruncateAt.END
        })
        if (sub != null) v.addView(TextView(this).apply {
            text = sub
            setTextColor(ContextCompat.getColor(this@MainActivity, R.color.psb_muted))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            maxLines = 1
            ellipsize = android.text.TextUtils.TruncateAt.END
        })
        parent.addView(v, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        return v
    }

    private fun switchRow(parent: LinearLayout, label: String, note: String, value: Boolean, onChange: (Boolean) -> Unit) {
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(12), dp(10), dp(12), dp(10))
        }
        val txt = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        txt.addView(TextView(this).apply {
            text = label
            setTextColor(ContextCompat.getColor(this@MainActivity, R.color.psb_text))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
        })
        txt.addView(TextView(this).apply {
            text = note
            setTextColor(ContextCompat.getColor(this@MainActivity, R.color.psb_muted))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
        })
        box.addView(txt, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        box.addView(SwitchCompat(this).apply {
            isChecked = value
            setOnCheckedChangeListener { _, on -> onChange(on) }
        })
        parent.addView(box)
    }

    private fun showTabsSheet() {
        sheet("${tabs.size} ${if (tabs.size == 1) "tab" else "tabs"}") { col, dialog ->
            val actions = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
            fun pill(text: String, grad: Boolean, click: () -> Unit) = TextView(this).apply {
                this.text = text
                gravity = Gravity.CENTER
                setTextColor(Color.WHITE)
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
                setTypeface(typeface, android.graphics.Typeface.BOLD)
                if (grad) setBackgroundResource(R.drawable.bg_btn_grad) else setBackgroundResource(R.drawable.bg_pill)
                setOnClickListener { click() }
            }
            actions.addView(pill("New tab", true) { dialog.dismiss(); openTab(START, false) },
                LinearLayout.LayoutParams(0, dp(44), 1f).apply { marginEnd = dp(8) })
            actions.addView(pill("Private tab", false) { dialog.dismiss(); openTab(START, true) },
                LinearLayout.LayoutParams(0, dp(44), 1f))
            col.addView(actions, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(8)
            })
            for (t in tabs.toList()) {
                val line = LinearLayout(this).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    setBackgroundResource(R.drawable.bg_row)
                }
                val label = row(LinearLayout(this), (if (t.isPrivate) "Private · " else "") +
                        (if (isStart(t.url)) "New tab" else t.title.ifBlank { displayUrl(t.url) }),
                    if (isStart(t.url)) "PS Browser" else displayUrl(t.url)) {
                    dialog.dismiss(); selectTab(t.id)
                }
                (label.parent as? ViewGroup)?.removeView(label)
                if (t.id == activeId) label.setBackgroundColor(Color.parseColor("#1AFA1E4E"))
                line.addView(label, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                line.addView(ImageButton(this).apply {
                    setImageResource(R.drawable.ic_close)
                    setColorFilter(ContextCompat.getColor(this@MainActivity, R.color.psb_muted))
                    setBackgroundResource(R.drawable.bg_row)
                    contentDescription = "Close tab"
                    setOnClickListener {
                        dialog.dismiss()
                        closeTab(t.id)
                        if (tabs.size > 0) showTabsSheet()
                    }
                }, LinearLayout.LayoutParams(dp(44), dp(44)))
                col.addView(line)
            }
        }
    }

    private fun showMenuSheet() {
        val tab = activeTab()
        val onPage = tab != null && !isStart(tab.url)
        sheet("PS Browser") { col, dialog ->
            fun item(label: String, sub: String? = null, enabled: Boolean = true, run: () -> Unit) {
                val v = row(col, label, sub) { dialog.dismiss(); run() }
                if (!enabled) { v.alpha = .4f; v.isEnabled = false; v.setOnClickListener(null) }
            }
            item("New tab") { openTab(START, false) }
            item("New private tab", "No history, cookies or cache are kept") { openTab(START, true) }
            item(if (tab != null && isBookmarked(tab.url)) "Remove bookmark" else "Bookmark this page",
                enabled = onPage && tab?.isPrivate == false) { toggleBookmark() }
            item("Bookmarks") { showBookmarksSheet() }
            item("Find in page", enabled = onPage) { showFindDialog() }
            item("Share", enabled = onPage) { sharePage() }
            item("Copy link", enabled = onPage) {
                val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                cm.setPrimaryClip(ClipData.newPlainText("link", tab?.url.orEmpty()))
                toast("Link copied")
            }
            item(if (tab?.desktop == true) "Mobile site" else "Desktop site", enabled = onPage) { toggleDesktop() }
            item("Save screenshot", enabled = onPage) { captureScreenshot() }
            item("Downloads") { startActivity(Intent(DownloadManager.ACTION_VIEW_DOWNLOADS)) }
            item("Clear browsing data", "Cookies, cache, site storage and history") { confirmClearData() }
            item("Settings") { showSettingsSheet() }
        }
    }

    private fun showShieldSheet() {
        val tab = activeTab() ?: return
        val host = Uri.parse(tab.url).host.orEmpty()
        sheet("Privacy Shield") { col, dialog ->
            col.addView(TextView(this).apply {
                text = if (!shieldEnabled) "Shield is off for every site."
                else if (host.isEmpty()) "Open a website to see what Shield blocked."
                else "${tab.blocked} trackers and ads blocked on $host"
                setTextColor(ContextCompat.getColor(this@MainActivity, R.color.psb_muted))
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
                setPadding(dp(4), 0, dp(4), dp(8))
            })
            if (host.isNotEmpty() && shieldEnabled) {
                val paused = pausedSites.contains(host)
                row(col, if (paused) "Turn Shield on for this site" else "Pause Shield for this site") {
                    dialog.dismiss(); togglePauseSite()
                }
            }
            row(col, if (shieldEnabled) "Turn Shield off everywhere" else "Turn Shield on") {
                dialog.dismiss()
                shieldEnabled = !shieldEnabled
                prefs.edit().putBoolean("shield", shieldEnabled).apply()
                activeTab()?.webView?.reload()
                updateTopBar()
            }
        }
    }

    private fun showBookmarksSheet() {
        val a = bookmarks()
        sheet("Bookmarks") { col, dialog ->
            if (a.length() == 0) {
                col.addView(TextView(this).apply {
                    text = "No bookmarks yet. Open a page and choose Bookmark this page."
                    setTextColor(ContextCompat.getColor(this@MainActivity, R.color.psb_muted))
                    setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
                    setPadding(dp(4), dp(4), dp(4), dp(8))
                })
            }
            for (i in 0 until a.length()) {
                val o = a.getJSONObject(i)
                val line = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL; gravity = Gravity.CENTER_VERTICAL }
                val r = row(LinearLayout(this), o.optString("t"), displayUrl(o.optString("u"))) {
                    dialog.dismiss(); navigateActive(o.optString("u"))
                }
                (r.parent as? ViewGroup)?.removeView(r)
                line.addView(r, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                line.addView(ImageButton(this).apply {
                    setImageResource(R.drawable.ic_close)
                    setColorFilter(ContextCompat.getColor(this@MainActivity, R.color.psb_muted))
                    setBackgroundResource(R.drawable.bg_row)
                    contentDescription = "Remove bookmark"
                    setOnClickListener {
                        val out = JSONArray()
                        for (j in 0 until a.length()) if (j != i) out.put(a.getJSONObject(j))
                        saveBookmarks(out)
                        dialog.dismiss()
                        showBookmarksSheet()
                    }
                }, LinearLayout.LayoutParams(dp(44), dp(44)))
                col.addView(line)
            }
        }
    }

    private fun showSettingsSheet() {
        sheet("Settings") { col, dialog ->
            fun save(key: String, v: Boolean) = prefs.edit().putBoolean(key, v).apply()
            switchRow(col, "Shield", "Block ads and trackers", shieldEnabled) { shieldEnabled = it; save("shield", it); updateTopBar() }
            switchRow(col, "Clean links", "Remove tracking parameters", cleanLinks) { cleanLinks = it; save("clean_links", it) }
            switchRow(col, "HTTPS first", "Try the secure version of a site first", httpsFirst) { httpsFirst = it; save("https_first", it) }
            switchRow(col, "Hide ad elements", "Hide common ad containers", cosmeticFilter) { cosmeticFilter = it; save("cosmetic", it) }
            switchRow(col, "Reject cookie banners", "Choose Reject when a site asks", rejectCookies) { rejectCookies = it; save("reject_cookies", it) }
            row(col, "Search engine", ENGINES[searchEngine]) {
                dialog.dismiss()
                val keys = ENGINES.keys.toList()
                AlertDialog.Builder(this)
                    .setTitle("Search engine")
                    .setSingleChoiceItems(ENGINES.values.toTypedArray(), keys.indexOf(searchEngine).coerceAtLeast(0)) { d, which ->
                        searchEngine = keys[which]
                        prefs.edit().putString("engine", searchEngine).apply()
                        d.dismiss()
                    }
                    .show()
            }
        }
    }

    // ---------------------------------------------------------------- actions

    private fun togglePauseSite() {
        val tab = activeTab() ?: return
        val host = Uri.parse(tab.url).host.orEmpty()
        if (host.isEmpty()) return
        if (pausedSites.remove(host)) toast("Shield on for $host") else {
            pausedSites.add(host)
            toast("Shield paused for $host")
        }
        tab.webView.reload()
        updateTopBar()
    }

    private fun toggleDesktop() {
        val tab = activeTab() ?: return
        tab.desktop = !tab.desktop
        tab.webView.settings.userAgentString = if (tab.desktop) DESKTOP_UA else null
        tab.webView.settings.useWideViewPort = true
        tab.webView.reload()
        toast(if (tab.desktop) "Desktop site" else "Mobile site")
    }

    private fun sharePage() {
        val tab = activeTab() ?: return
        val send = Intent(Intent.ACTION_SEND).apply {
            type = "text/plain"
            putExtra(Intent.EXTRA_SUBJECT, tab.title)
            putExtra(Intent.EXTRA_TEXT, tab.url)
        }
        startActivity(Intent.createChooser(send, "Share page"))
    }

    private fun showFindDialog() {
        val wv = activeTab()?.webView ?: return
        val input = EditText(this).apply {
            hint = "Find in page"
            setSingleLine()
            setPadding(dp(20), dp(16), dp(20), dp(16))
        }
        val dialog = AlertDialog.Builder(this)
            .setView(input)
            .setPositiveButton("Next", null)
            .setNeutralButton("Previous", null)
            .setNegativeButton("Done") { _, _ -> wv.clearMatches() }
            .setOnCancelListener { wv.clearMatches() }
            .create()
        dialog.setOnShowListener {
            dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener { wv.findNext(true) }
            dialog.getButton(AlertDialog.BUTTON_NEUTRAL).setOnClickListener { wv.findNext(false) }
            input.requestFocus()
            (getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager)
                .showSoftInput(input, InputMethodManager.SHOW_IMPLICIT)
        }
        input.addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, st: Int, c: Int, a: Int) {}
            override fun onTextChanged(s: CharSequence?, st: Int, b: Int, c: Int) {}
            override fun afterTextChanged(s: Editable?) {
                val q = s?.toString().orEmpty()
                if (q.isEmpty()) wv.clearMatches() else wv.findAllAsync(q)
            }
        })
        dialog.show()
    }

    private fun confirmClearData() {
        AlertDialog.Builder(this)
            .setTitle("Clear browsing data?")
            .setMessage("This signs you out of sites and removes cookies, cached files and site storage.")
            .setPositiveButton("Clear") { _, _ ->
                CookieManager.getInstance().removeAllCookies(null)
                CookieManager.getInstance().flush()
                WebStorage.getInstance().deleteAllData()
                for (t in tabs) {
                    t.webView.clearCache(true)
                    t.webView.clearHistory()
                    t.webView.clearFormData()
                }
                toast("Browsing data cleared")
            }
            .setNegativeButton("Cancel", null)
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
            toast("Screenshot saved to Pictures/PSBrowser")
        } else {
            toast("Could not save the screenshot")
        }
    }

    private fun toast(text: String) = Toast.makeText(this, text, Toast.LENGTH_SHORT).show()

    private fun hideKeyboard() {
        val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
        imm.hideSoftInputFromWindow(urlBar.windowToken, 0)
    }
}
