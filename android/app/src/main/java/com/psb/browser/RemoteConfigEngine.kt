package com.psb.browser

import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.Executors

/**
 * Fetches daily live UI tokens, announcements, and extra shield rules
 * from the GitHub + jsDelivr free global CDN.
 */
object RemoteConfigEngine {
    private const val CDN_BASE =
        "https://cdn.jsdelivr.net/gh/pahansathsara837-del/PS-Browser@main/remote"

    private val executor = Executors.newSingleThreadExecutor()

    @Volatile
    var extraTrackerDomains: Set<String> = emptySet()
        private set

    fun refreshAsync() {
        executor.execute {
            try {
                val url = URL("$CDN_BASE/shield-rules.json?t=${System.currentTimeMillis() / 60000}")
                val conn = (url.openConnection() as HttpURLConnection).apply {
                    connectTimeout = 4000
                    readTimeout = 4000
                }
                if (conn.responseCode == 200) {
                    val text = conn.inputStream.bufferedReader().use { it.readText() }
                    val json = JSONObject(text)
                    val arr = json.optJSONArray("trackerDomains")
                    if (arr != null) {
                        val set = HashSet<String>(arr.length())
                        for (i in 0 until arr.length()) {
                            val d = arr.optString(i).trim().lowercase()
                            if (d.isNotEmpty()) set.add(d)
                        }
                        extraTrackerDomains = set
                    }
                }
                conn.disconnect()
            } catch (_: Exception) {
                // Offline fallback: keep bundled shared/shield rules
            }
        }
    }
}
