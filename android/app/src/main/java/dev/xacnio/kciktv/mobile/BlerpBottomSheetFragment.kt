package dev.xacnio.kciktv.mobile

import android.annotation.SuppressLint
import android.app.Dialog
import android.os.Bundle
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import com.google.android.material.bottomsheet.BottomSheetBehavior
import com.google.android.material.bottomsheet.BottomSheetDialog
import com.google.android.material.bottomsheet.BottomSheetDialogFragment
import dev.xacnio.kciktv.databinding.BottomSheetBlerpBinding
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.shared.util.UrlSafety
import dev.xacnio.kciktv.R

class BlerpBottomSheetFragment : BottomSheetDialogFragment() {

    private var _binding: BottomSheetBlerpBinding? = null
    private val binding get() = _binding!!

    override fun onCreateDialog(savedInstanceState: Bundle?): Dialog {
        val dialog = super.onCreateDialog(savedInstanceState) as BottomSheetDialog
        dialog.setOnShowListener {
            val bottomSheet = dialog.findViewById<View>(com.google.android.material.R.id.design_bottom_sheet) as FrameLayout?
            bottomSheet?.let {
                val behavior = BottomSheetBehavior.from(it)
                val displayMetrics = resources.displayMetrics
                val height = (displayMetrics.heightPixels * 0.90).toInt()
                
                it.layoutParams.height = height
                behavior.peekHeight = height
                behavior.state = BottomSheetBehavior.STATE_EXPANDED
                
                behavior.isDraggable = false
                behavior.isHideable = true

                // Dragging is enabled only while the header/handle is touched
                val dragToggleListener = View.OnTouchListener { _, event ->
                    when (event.action) {
                        android.view.MotionEvent.ACTION_DOWN -> {
                            behavior.isDraggable = true
                        }
                        android.view.MotionEvent.ACTION_UP, android.view.MotionEvent.ACTION_CANCEL -> {
                            // Re-locked once the sheet settles, so the drag can finish
                        }
                    }
                    false
                }

                binding.blerpHeader.setOnTouchListener(dragToggleListener)
                binding.blerpHandle.setOnTouchListener(dragToggleListener)

                behavior.addBottomSheetCallback(object : BottomSheetBehavior.BottomSheetCallback() {
                    override fun onStateChanged(bottomSheet: View, newState: Int) {
                        if (newState == BottomSheetBehavior.STATE_EXPANDED || newState == BottomSheetBehavior.STATE_COLLAPSED) {
                            behavior.isDraggable = false
                        }
                    }
                    override fun onSlide(bottomSheet: View, slideOffset: Float) {}
                })
            }
        }
        return dialog
    }

    private var persistentWebView: WebView? = null
    private var isUrlLoaded = false

    // Page the fallback JS bridge trusts calls from; read off the UI thread
    @Volatile
    private var currentPageUrl: String? = null

    override fun onCreateView(
        inflater: LayoutInflater,
        container: ViewGroup?,
        savedInstanceState: Bundle?
    ): View {
        val url = arguments?.getString("url") ?: ""
        
        if (_binding == null) {
            _binding = BottomSheetBlerpBinding.inflate(inflater, container, false)
            persistentWebView = binding.blerpWebView
            setupWebView()
        } else {
            val root = binding.root
            (root.parent as? ViewGroup)?.removeView(root)
        }

        // Re-inject on every show so a session change is picked up
        injectCookies()

        if (!isUrlLoaded && url.isNotEmpty()) {
            persistentWebView?.loadUrl(url)
            isUrlLoaded = true
        }

        return binding.root
    }

    override fun onViewCreated(view: View, savedInstanceState: Bundle?) {
        super.onViewCreated(view, savedInstanceState)
        
        binding.sheetTitle.text = "Blerp"
        binding.sheetSubtitle.visibility = View.GONE
        
        binding.btnClose.setOnClickListener { dismiss() }
        
        binding.btnMenu.setOnClickListener { v ->
            val popup = android.widget.PopupMenu(requireContext(), v)
            val currentUrl = persistentWebView?.url ?: arguments?.getString("url") ?: "https://blerp.com"
            val pm = requireContext().packageManager
            
            popup.menu.add(getString(R.string.refresh)).setOnMenuItemClickListener {
                persistentWebView?.reload()
                true
            }
            
            // Resolve a generic URL to find the default browser app
            val browserCheckIntent = android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse("https://google.com"))
            val browserResolve = pm.resolveActivity(browserCheckIntent, android.content.pm.PackageManager.MATCH_DEFAULT_ONLY)
            var browserLabel = getString(R.string.browser_label_fallback)
            var browserPkg: String? = null
            
            if (browserResolve != null) {
                val pkg = browserResolve.activityInfo.packageName
                if (pkg != "android" && !pkg.contains("resolver") && !pkg.contains("start")) {
                     browserLabel = browserResolve.loadLabel(pm).toString()
                     browserPkg = pkg
                }
            }
            
            popup.menu.add(getString(R.string.open_in_format, browserLabel)).setOnMenuItemClickListener {
                try {
                    val intent = android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse(currentUrl))
                    if (browserPkg != null) {
                        intent.setPackage(browserPkg)
                    }
                    startActivity(intent)
                    dismiss()
                } catch (e: Exception) {
                     try {
                        startActivity(android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse(currentUrl)))
                         dismiss()
                    } catch (e2: Exception) {}
                }
                true
            }
            
            popup.menu.add(getString(R.string.copy_link)).setOnMenuItemClickListener {
                val clipboard = requireContext().getSystemService(android.content.Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
                val clip = android.content.ClipData.newPlainText("URL", currentUrl)
                clipboard.setPrimaryClip(clip)
                true
            }
            
            popup.show()
        }
    }

    override fun onDismiss(dialog: android.content.DialogInterface) {
        super.onDismiss(dialog)
        (activity as? MobilePlayerActivity)?.let {
            it.startBlerpCleanupTimer()
            // The viewer may have just signed in, which is what the ticker was missing
            it.ensureBlerpEarnTicker()
            it.onBlerpWebClosed()
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun setupWebView() {
        val webView = persistentWebView ?: return
        with(webView) {
            isVerticalScrollBarEnabled = false
            isHorizontalScrollBarEnabled = false
            scrollBarStyle = View.SCROLLBARS_OUTSIDE_OVERLAY

            val chromeUserAgent = "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Mobile Safari/537.36 OPR/94.0.0.0"
            settings.userAgentString = chromeUserAgent
            
            settings.javaScriptEnabled = true
            settings.domStorageEnabled = true
            settings.databaseEnabled = true
            settings.allowFileAccess = false
            settings.allowContentAccess = false
            
            val cookieManager = CookieManager.getInstance()
            cookieManager.setAcceptCookie(true)
            cookieManager.setAcceptThirdPartyCookies(this, true)

            // The bridge exists only in Blerp frames; the fallback checks the page itself
            if (WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) {
                WebViewCompat.addWebMessageListener(
                    this,
                    POINTS_BRIDGE_NAME,
                    BLERP_ORIGINS
                ) { _, message, sourceOrigin, _, _ ->
                    if (UrlSafety.isBlerpSite(sourceOrigin.toString())) {
                        // getData() throws for non-string payloads
                        runCatching { message.data }.getOrNull()?.let { handleBridgeMessage(it) }
                    }
                }
            } else {
                addJavascriptInterface(PointsBridge(), POINTS_BRIDGE_NAME)
            }

            // Blerp's bundle grabs window.fetch on load, so the patch must run before page scripts
            if (WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) {
                try {
                    WebViewCompat.addDocumentStartJavaScript(
                        this,
                        POINTS_INTERCEPTOR_SCRIPT,
                        BLERP_ORIGINS
                    )
                    android.util.Log.d("BlerpSheet", "Registered document start interceptor")
                } catch (e: Exception) {
                    android.util.Log.w("BlerpSheet", "Could not register document start script", e)
                }
            } else {
                android.util.Log.w("BlerpSheet", "DOCUMENT_START_SCRIPT unsupported, using late injection")
            }

            webViewClient = object : WebViewClient() {
                override fun shouldOverrideUrlLoading(view: WebView?, request: WebResourceRequest?): Boolean {
                    return false
                }
                override fun doUpdateVisitedHistory(view: WebView?, url: String?, isReload: Boolean) {
                    currentPageUrl = url
                }
                override fun onPageStarted(view: WebView?, url: String?, favicon: android.graphics.Bitmap?) {
                    currentPageUrl = url
                    if (_binding != null) {
                        binding.blerpProgress.visibility = View.VISIBLE
                        injectCookies()
                    }
                    injectPointsInterceptor(view)
                }
                override fun onPageFinished(view: WebView?, url: String?) {
                    currentPageUrl = url
                    injectPointsInterceptor(view)

                    if (_binding != null) {
                        binding.blerpProgress.visibility = View.GONE
                        CookieManager.getInstance().flush()

                        // Only Blerp's own cookies may become the saved Blerp session
                        if (url != null && UrlSafety.isBlerpSite(url)) {
                            try {
                                val cookies = CookieManager.getInstance().getCookie(url)
                                if (cookies != null) {
                                    val context = context ?: return@onPageFinished
                                    val prefs = dev.xacnio.kciktv.shared.data.prefs.AppPreferences(context)
                                    prefs.savedBlerpCookies = cookies
                                }
                            } catch (e: Exception) {}
                        }
                        
                        // Disabled: hid Blerp's nav chrome and made /x/ pages fullscreen
                        // view?.evaluateJavascript("""
                        //     (function() {
                        //         function doCleanup() {
                        //             var isExtensionView = window.location.pathname.startsWith('/x/');
                                    
                        //             if (!isExtensionView) {
                        //                 var existingStyle = document.getElementById('blerp-cleanup-style');
                        //                 if (existingStyle) existingStyle.remove();
                        //                 document.body.style.overflow = '';
                        //                 document.documentElement.style.overflow = '';
                        //                 return;
                        //             }

                        //             if (!document.getElementById('blerp-cleanup-style')) {
                        //                 var style = document.createElement('style');
                        //                 style.id = 'blerp-cleanup-style';
                        //                 style.innerHTML = '#nav-bar { display: none !important; }';
                        //                 document.head.appendChild(style);
                        //             }

                        //             var container = document.getElementById('blerp-main-container');
                        //             var navBar = document.getElementById('nav-bar');
                        //             if (navBar) {
                        //                 var nextDiv = navBar.nextElementSibling;
                        //                 if (nextDiv) {
                        //                     // 1. Path: nav-bar -> next div -> child().child().child()
                        //                     var target = nextDiv;
                        //                     for(var i=0; i<3; i++) { if(target && target.children) target = target.children[0]; }
                                            
                        //                     if (target && target.children) {
                        //                         if (target.children[0]) target.children[0].style.display = 'none';
                                                
                        //                         if (target.children[1] && target.children[1].children && target.children[1].children[0]) {
                        //                             target.children[1].children[0].style.display = 'none';
                        //                         }
                        //                     }

                        //                     var nextDiv2 = nextDiv.nextElementSibling;
                        //                     if (nextDiv2 && nextDiv2.children) {
                        //                         if (nextDiv2.children[0]) nextDiv2.children[0].style.display = 'none';
                                                
                        //                         if (nextDiv2.children[0] && nextDiv2.children[0].children) {
                        //                             if (nextDiv2.children[0].children[0]) nextDiv2.children[0].children[0].style.display = 'none';
                        //                         }

                        //                         if (nextDiv2.children[1] && nextDiv2.children[1].children) {
                        //                             if (nextDiv2.children[1].children[1]) nextDiv2.children[1].children[1].style.display = 'none';
                        //                         }
                        //                     }
                        //                 }
                        //             }

                        //             if (container) {
                        //                  container.style.width = '100vw';
                        //                  container.style.height = '100vh';
                        //                  container.style.maxWidth = '100vw';
                        //                  container.style.maxHeight = '100vh';
                        //                  container.style.position = 'fixed';
                        //                  container.style.top = '0';
                        //                  container.style.left = '0';
                        //                  container.style.margin = '0';
                        //                  container.style.padding = '0';
                        //                  container.style.overflow = 'auto';
                                         
                        //                  document.body.style.margin = '0';
                        //                  document.body.style.padding = '0';
                        //                  document.body.style.overflow = 'hidden';
                        //                  document.documentElement.style.margin = '0';
                        //                  document.documentElement.style.padding = '0';
                        //                  document.documentElement.style.overflow = 'hidden';
                        //             }
                        //         }

                        //         // Run immediately
                        //         doCleanup();

                        //         // Monitor for URL changes (important for SPA navigation)
                        //         if (!window.blerpObserverAttached) {
                        //             window.blerpObserverAttached = true;
                        //             var lastHref = window.location.href;
                        //             var observer = new MutationObserver(function() {
                        //                 if (lastHref !== window.location.href) {
                        //                     lastHref = window.location.href;
                        //                     doCleanup();
                        //                     // Extra retry as DOM might still be loading
                        //                     setTimeout(doCleanup, 500);
                        //                 }
                        //             });
                        //             observer.observe(document, {subtree: true, childList: true});
                        //         }
                                
                        //         // Reliable periodic check
                        //         setInterval(doCleanup, 2000);
                        //     })();
                        // """.trimIndent(), null)
                    }
                }
            }

            webChromeClient = object : WebChromeClient() {
                override fun onProgressChanged(view: WebView?, newProgress: Int) {
                    if (newProgress == 100 && _binding != null) {
                        binding.blerpProgress.visibility = View.GONE
                    }
                }
            }
        }
    }

    /** Keeps the Blerp button in sync with points the sheet's own requests report. */
    private fun handleBridgeMessage(raw: String) {
        val msg = try { org.json.JSONObject(raw) } catch (e: Exception) { return }
        if (!msg.has("value")) return
        val host = activity as? MobilePlayerActivity
        when (msg.optString("type")) {
            "points" -> host?.updateBlerpPointsBadge(msg.optInt("value"))
            "manual" -> host?.updateBlerpManualRewardHint(msg.optBoolean("value"))
            "debug" -> android.util.Log.d("BlerpSheet", "js: ${msg.optString("value")}")
        }
    }

    /** Fallback bridge for WebViews without WEB_MESSAGE_LISTENER: same messages, page origin checked. */
    private inner class PointsBridge {
        @android.webkit.JavascriptInterface
        fun postMessage(message: String) {
            if (!UrlSafety.isBlerpSite(currentPageUrl)) return
            handleBridgeMessage(message)
        }
    }

    /** Late-injection fallback for WebViews without DOCUMENT_START_SCRIPT support. */
    private fun injectPointsInterceptor(view: WebView?) {
        if (WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) return
        val webView = view ?: persistentWebView ?: return
        if (!UrlSafety.isBlerpSite(webView.url)) return
        webView.evaluateJavascript(POINTS_INTERCEPTOR_SCRIPT, null)
    }

    private fun injectCookies() {
        val webView = persistentWebView ?: return
        try {
            val context = context ?: return
            val prefs = dev.xacnio.kciktv.shared.data.prefs.AppPreferences(context)
            val cookieManager = CookieManager.getInstance()
            
            cookieManager.setAcceptCookie(true)
            cookieManager.setAcceptThirdPartyCookies(webView, true)

            val savedCookies = prefs.savedCookies
            
            fun injectKickCookie(cookie: String) {
                val trimmed = cookie.trim()
                if (trimmed.isEmpty()) return
                
                val nameValue = trimmed.split(";")[0].trim()
                if (nameValue.isEmpty() || !nameValue.contains("=")) return
                
                val key = nameValue.split("=")[0].trim().lowercase()
                if (key == "path" || key == "domain" || key == "expires" || key == "samesite" || key == "secure" || key == "httponly") return

                // Lax: sent on top-level navigations (Kick sign-in from Blerp), not on other sites' subrequests
                val baseFlags = "; Domain=.kick.com; Path=/; Secure; SameSite=Lax"
                
                cookieManager.setCookie("https://kick.com", nameValue + baseFlags)
                cookieManager.setCookie("https://www.kick.com", nameValue + baseFlags)
                cookieManager.setCookie("https://account.kick.com", nameValue + baseFlags)
            }

            if (savedCookies != null) {
                val groups = savedCookies.split("|:|")
                for (group in groups) {
                    if (group.isNotBlank()) {
                        val cookies = group.split(";")
                        for (c in cookies) {
                            injectKickCookie(c)
                        }
                    }
                }
            }
            
            val authToken = prefs.authToken
            if (!authToken.isNullOrEmpty()) {
                val baseFlags = "; Domain=.kick.com; Path=/; Secure; SameSite=Lax"
                val tokens = listOf("kick_session", "session_token")
                val domains = listOf("https://kick.com", "https://www.kick.com", "https://account.kick.com")
                
                for (tokenKey in tokens) {
                    for (domain in domains) {
                        cookieManager.setCookie(domain, "$tokenKey=$authToken$baseFlags")
                    }
                }
            }
            
            val savedBlerpCookies = prefs.savedBlerpCookies
            if (!savedBlerpCookies.isNullOrEmpty()) {
                val bCookies = savedBlerpCookies.split(";")
                for (c in bCookies) {
                    val trimmed = c.trim()
                    if (trimmed.isNotBlank() && trimmed.contains("=")) {
                        val nameValue = trimmed.split(";")[0].trim()
                        
                        // .blerp.com so the cookies persist across subdomains
                        val baseBlerpFlags = "; Domain=.blerp.com; Path=/; Secure; SameSite=None"
                        
                        cookieManager.setCookie("https://blerp.com", "$nameValue$baseBlerpFlags")
                        cookieManager.setCookie("https://www.blerp.com", "$nameValue$baseBlerpFlags")
                    }
                }
            }

            cookieManager.flush()
        } catch (e: Exception) {
            android.util.Log.e("BlerpSheet", "Error in injectCookies", e)
        }
    }

    override fun onDestroyView() {
        super.onDestroyView()
    }

    companion object {
        private const val POINTS_BRIDGE_NAME = "KickTvBlerpBridge"
        private val BLERP_ORIGINS = setOf("https://blerp.com", "https://*.blerp.com")

        /** Wraps fetch/XHR to read point balances from Blerp's GraphQL responses; shouldInterceptRequest can't see bodies. */
        private val POINTS_INTERCEPTOR_SCRIPT = """
            (function() {
              if (window.__kickTvBlerpHooked) return;
              window.__kickTvBlerpHooked = true;

              var ENDPOINT = 'api.blerp.com/graphql';

              function send(type, value) {
                try { $POINTS_BRIDGE_NAME.postMessage(JSON.stringify({ type: type, value: value })); } catch (e) {}
              }

              function log(message) {
                send('debug', String(message));
              }

              // The ChannelViewerEdge sits at a different depth per operation, so walk for it
              function findEdge(node, depth) {
                if (!node || typeof node !== 'object' || depth > 12) return null;
                if (Array.isArray(node)) {
                  for (var i = 0; i < node.length; i++) {
                    var found = findEdge(node[i], depth + 1);
                    if (found !== null) return found;
                  }
                  return null;
                }
                if (typeof node.points === 'number' &&
                    (node.__typename === 'ChannelViewerEdge' || 'lastIncrementedAt' in node)) {
                  return node;
                }
                for (var key in node) {
                  var nested = findEdge(node[key], depth + 1);
                  if (nested !== null) return nested;
                }
                return null;
              }

              function report(text) {
                try {
                  var edge = findEdge(JSON.parse(text), 0);
                  if (!edge) return;
                  log('points=' + edge.points + ' showManual=' + edge.showManualButton);
                  send('points', edge.points);
                  if (typeof edge.showManualButton === 'boolean') {
                    send('manual', edge.showManualButton);
                  }
                } catch (e) {
                  log('report failed: ' + e);
                }
              }

              var originalFetch = window.fetch;
              if (originalFetch) {
                window.fetch = function() {
                  var args = arguments;
                  var target = args[0];
                  var url = (typeof target === 'string') ? target : ((target && target.url) || '');
                  return originalFetch.apply(this, args).then(function(response) {
                    if (url.indexOf(ENDPOINT) === -1) return response;
                    if (!response.body || response.status === 204 || response.status === 205) {
                      return response;
                    }
                    // Read the body and hand the page a fresh Response; clone() never resolved here
                    return response.text().then(function(text) {
                      report(text);
                      var replacement = new Response(text, {
                        status: response.status,
                        statusText: response.statusText,
                        headers: response.headers
                      });
                      try {
                        Object.defineProperty(replacement, 'url', { value: response.url });
                      } catch (e) {}
                      return replacement;
                    }, function(err) {
                      log('body read failed: ' + err);
                      return response;
                    });
                  });
                };
              }

              var originalOpen = XMLHttpRequest.prototype.open;
              XMLHttpRequest.prototype.open = function(method, url) {
                this.__kickTvUrl = url;
                return originalOpen.apply(this, arguments);
              };

              var originalSend = XMLHttpRequest.prototype.send;
              XMLHttpRequest.prototype.send = function() {
                var xhr = this;
                xhr.addEventListener('load', function() {
                  if (xhr.__kickTvUrl && String(xhr.__kickTvUrl).indexOf(ENDPOINT) !== -1) {
                    report(xhr.responseText);
                  }
                });
                return originalSend.apply(this, arguments);
              };
            })();
        """.trimIndent()

        fun newInstance(url: String): BlerpBottomSheetFragment {
            return BlerpBottomSheetFragment().apply {
                arguments = Bundle().apply {
                    putString("url", url)
                }
            }
        }
    }
}
