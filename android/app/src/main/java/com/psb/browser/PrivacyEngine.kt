package com.psb.browser

import android.content.Context
import android.net.Uri
import org.json.JSONObject
import java.net.URLEncoder
import java.util.Locale

class PrivacyEngine(context: Context) {
    private val exactParams = HashSet<String>()
    private val prefixParams = ArrayList<String>()
    private val debounceRules = ArrayList<DebounceRule>()
    private val shieldHosts = HashSet<String>()

    data class DebounceRule(val host: String, val path: String, val params: List<String>)

    init {
        loadTrackingParams(context)
        loadDebounceRules(context)
        loadShieldHosts(context)
    }

    private fun readAsset(context: Context, path: String): String {
        return context.assets.open(path).bufferedReader().use { it.readText() }
    }

    private fun loadTrackingParams(context: Context) {
        val json = JSONObject(readAsset(context, "privacy/tracking-params.json"))
        val arr = json.getJSONArray("params")
        for (i in 0 until arr.length()) {
            val p = arr.getString(i)
            if (p.endsWith("*")) {
                prefixParams.add(p.removeSuffix("*"))
            } else {
                exactParams.add(p)
            }
        }
    }

    private fun loadDebounceRules(context: Context) {
        val json = JSONObject(readAsset(context, "privacy/debounce.json"))
        val arr = json.getJSONArray("rules")
        for (i in 0 until arr.length()) {
            val obj = arr.getJSONObject(i)
            val paramsArr = obj.getJSONArray("params")
            val params = (0 until paramsArr.length()).map { paramsArr.getString(it) }
            debounceRules.add(DebounceRule(obj.getString("host"), obj.getString("path"), params))
        }
    }

    private fun loadShieldHosts(context: Context) {
        val json = JSONObject(readAsset(context, "shield/fallback-rules.json"))
        val arr = json.getJSONArray("domains")
        for (i in 0 until arr.length()) {
            shieldHosts.add(arr.getString(i).lowercase(Locale.US))
        }
    }

    private fun isTrackedParam(name: String): Boolean {
        if (exactParams.contains(name)) return true
        return prefixParams.any { name.startsWith(it) }
    }

    fun cleanUrl(raw: String): String? {
        val uri = runCatching { Uri.parse(raw) }.getOrNull() ?: return null
        val scheme = uri.scheme?.lowercase(Locale.US) ?: return null
        if (scheme != "http" && scheme != "https") return null

        val host = uri.host?.lowercase(Locale.US)
        val path = uri.path ?: ""
        var current = uri
        var changed = false

        if (host != null) {
            val rule = debounceRules.firstOrNull {
                host.equals(it.host, ignoreCase = true) && (it.path == "*" || path == it.path)
            }
            if (rule != null) {
                for (p in rule.params) {
                    val target = current.getQueryParameter(p)
                    if (!target.isNullOrBlank() && (target.startsWith("http://") || target.startsWith("https://"))) {
                        current = Uri.parse(target)
                        changed = true
                        break
                    }
                }
            }
        }

        val names = current.queryParameterNames
        if (names.isNotEmpty() && names.any { isTrackedParam(it) }) {
            val builder = current.buildUpon().clearQuery()
            for (name in names) {
                if (!isTrackedParam(name)) {
                    for (value in current.getQueryParameters(name)) {
                        builder.appendQueryParameter(name, value)
                    }
                }
            }
            return builder.build().toString()
        }

        return if (changed) current.toString() else null
    }

    fun httpsUpgrade(raw: String): String? {
        if (!raw.startsWith("http://")) return null
        val uri = runCatching { Uri.parse(raw) }.getOrNull() ?: return null
        val host = uri.host?.lowercase(Locale.US) ?: return null
        if (uri.port != -1 || isLocalHost(host)) return null
        return uri.buildUpon().scheme("https").build().toString()
    }

    fun isLocalHost(host: String): Boolean {
        val h = host.trimEnd('.').lowercase(Locale.US)
        return h == "localhost" || h.endsWith(".localhost") || h.endsWith(".local") ||
            h.endsWith(".lan") || h.startsWith("127.") || h.startsWith("192.168.") ||
            h.startsWith("10.")
    }

    fun shouldBlock(requestHost: String, topHost: String): Boolean {
        val h = requestHost.trimEnd('.').lowercase(Locale.US)
        val t = topHost.trimEnd('.').lowercase(Locale.US)
        if (h.isEmpty()) return false
        if (t.isNotEmpty() && (h == t || h.endsWith(".$t") || t.endsWith(".$h"))) {
            return false
        }
        var rest = h
        while (true) {
            if (shieldHosts.contains(rest)) return true
            val dot = rest.indexOf('.')
            if (dot < 0) return false
            rest = rest.substring(dot + 1)
        }
    }

    fun resolveInput(input: String, engineId: String): String {
        val q = input.trim()
        if (q.isEmpty()) return "file:///android_asset/start.html"
        if (q.startsWith("file:///android_asset/")) return q
        if (q.startsWith("http://") || q.startsWith("https://")) return q
        if (!q.contains(' ') && q.contains('.')) {
            return "https://$q"
        }
        val encoded = URLEncoder.encode(q, "UTF-8")
        return when (engineId) {
            "duckduckgo" -> "https://duckduckgo.com/?q=$encoded"
            "brave" -> "https://search.brave.com/search?q=$encoded"
            "startpage" -> "https://www.startpage.com/do/search?q=$encoded"
            "bing" -> "https://www.bing.com/search?q=$encoded"
            else -> "https://www.google.com/search?q=$encoded"
        }
    }

    fun domShieldScript(cosmetic: Boolean, rejectCookies: Boolean): String {
        val css = if (cosmetic) {
            "if(!document.getElementById('__psb_cosmetic')){const s=document.createElement('style');s.id='__psb_cosmetic';s.textContent='ins.adsbygoogle,[id^=\"google_ads_\"],[id^=\"div-gpt-ad\"],[data-ad-slot],.adsbygoogle,.ad-banner,.ad-container,.sponsored-ad{display:none!important}';(document.head||document.documentElement).appendChild(s);}"
        } else ""
        val cookies = if (rejectCookies) {
            "if(!window.__psbCookieDone){const sels=['#onetrust-reject-all-handler','.fc-cta-do-not-consent','#CybotCookiebotDialogBodyButtonDecline','[data-testid=\"reject-all\"]','[data-cookiefirst-action=\"reject\"]','.cc-deny','.cky-btn-reject','button[id*=\"reject\" i]','button[class*=\"reject\" i]'];const rx=/^(reject all|reject cookies|decline all|decline|only necessary|necessary only|use necessary cookies only|refuse all|deny all)$/i;const tryReject=()=>{for(const sel of sels){const b=document.querySelector(sel);if(b&&b.offsetParent!==null){b.click();window.__psbCookieDone=true;return true}}for(const b of document.querySelectorAll('button,[role=button]')){if(b.offsetParent!==null&&rx.test((b.textContent||'').trim())){b.click();window.__psbCookieDone=true;return true}}return false};if(!tryReject()){const ob=new MutationObserver(()=>{if(tryReject())ob.disconnect()});ob.observe(document.documentElement,{childList:true,subtree:true});setTimeout(()=>ob.disconnect(),6000)}}"
        } else ""
        return "(()=>{$css$cookies})()"
    }
}
