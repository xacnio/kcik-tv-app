package dev.xacnio.kciktv.mobile

import android.annotation.SuppressLint
import android.app.Dialog
import android.content.Context
import android.content.DialogInterface
import android.os.Bundle
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import com.google.android.material.bottomsheet.BottomSheetBehavior
import com.google.android.material.bottomsheet.BottomSheetDialog
import com.google.android.material.bottomsheet.BottomSheetDialogFragment
import dev.xacnio.kciktv.databinding.BottomSheetBlerpBinding
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.mobile.ui.player.WebViewManager
import dev.xacnio.kciktv.R

class InternalBrowserSheet : BottomSheetDialogFragment() {

    private var _binding: BottomSheetBlerpBinding? = null
    private val binding get() = _binding!!

    override fun onCreateDialog(savedInstanceState: Bundle?): Dialog {
        val dialog = super.onCreateDialog(savedInstanceState) as BottomSheetDialog
        dialog.setOnShowListener {
            val bottomSheet = dialog.findViewById<View>(com.google.android.material.R.id.design_bottom_sheet) as FrameLayout?
            bottomSheet?.let {
                val behavior = BottomSheetBehavior.from(it)
                val displayMetrics = dialog.context.resources.displayMetrics
                val height = displayMetrics.heightPixels
                
                it.layoutParams.height = height
                behavior.peekHeight = height
                behavior.state = BottomSheetBehavior.STATE_EXPANDED
                behavior.skipCollapsed = true
                behavior.isDraggable = false
            }
        }
        return dialog
    }

    override fun onCreateView(inflater: LayoutInflater, container: ViewGroup?, savedInstanceState: Bundle?): View {
        _binding = BottomSheetBlerpBinding.inflate(inflater, container, false)
        
        val url = arguments?.getString("url") ?: "https://kick.com"
        binding.sheetTitle.text = android.net.Uri.parse(url).host ?: "In App Browser"
        
        binding.btnClose.setOnClickListener { dismiss() }
        
        binding.btnMenu.setOnClickListener { view ->
            val popup = android.widget.PopupMenu(requireContext(), view)
            
            val currentUrl = binding.blerpWebView.url ?: url
            val pm = requireContext().packageManager
            
            popup.menu.add(getString(R.string.refresh)).setOnMenuItemClickListener {
                binding.blerpWebView.reload()
                true
            }

            // Resolve the default browser first so it can be excluded from the app search
            val browserCheckIntent = android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse("https://google.com"))
            val browserResolve = pm.resolveActivity(browserCheckIntent, android.content.pm.PackageManager.MATCH_DEFAULT_ONLY)
            
            var browserPkg: String? = null
            var browserLabel = getString(R.string.browser_label_fallback)

            if (browserResolve != null) {
                val pkg = browserResolve.activityInfo.packageName
                if (pkg != "android" && !pkg.contains("resolver") && !pkg.contains("start")) {
                     browserPkg = pkg
                     browserLabel = browserResolve.loadLabel(pm).toString()
                }
            }

            val externalAppData = dev.xacnio.kciktv.mobile.util.DialogUtils.getExternalAppIntent(requireContext(), currentUrl)
            if (externalAppData != null) {
                val (appIntent, _, appLabel) = externalAppData
                popup.menu.add(getString(R.string.open_in_format, appLabel)).setOnMenuItemClickListener {
                     try {
                         startActivity(appIntent)
                         dismiss()
                     } catch (e: Exception) {}
                     true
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
            
            popup.menu.add(getString(R.string.share_with)).setOnMenuItemClickListener {
                 try {
                     val shareIntent = android.content.Intent(android.content.Intent.ACTION_SEND)
                     shareIntent.type = "text/plain"
                     shareIntent.putExtra(android.content.Intent.EXTRA_TEXT, currentUrl)
                     startActivity(android.content.Intent.createChooser(shareIntent, "Share via"))
                 } catch (e: Exception) {}
                 true
            }
            
            popup.show()
        }
        
        setupWebView()
        return binding.root
    }

    private fun handleBlerpUrl(context: Context, url: String): Boolean {
        if (dev.xacnio.kciktv.shared.util.UrlSafety.isBlerpUrl(url)) {
             val prefs = dev.xacnio.kciktv.shared.data.prefs.AppPreferences(context)
             
             if (prefs.blerpEnabled) {
                 val activity = (context as? android.app.Activity) 
                     ?: (context as? android.content.ContextWrapper)?.baseContext as? android.app.Activity
                 
                 if (activity is dev.xacnio.kciktv.mobile.MobilePlayerActivity) {
                     dismiss()
                     activity.cachedBlerpFragment = dev.xacnio.kciktv.mobile.BlerpBottomSheetFragment.newInstance(url)
                     activity.cachedBlerpFragment?.show(activity.supportFragmentManager, "blerp_sheet")
                     return true
                 }
             } else {
                 try {
                     androidx.appcompat.app.AlertDialog.Builder(context)
                         .setTitle("Blerp Overlay")
                         .setMessage(getString(R.string.blerp_overlay_disabled_message))
                         .setPositiveButton(getString(R.string.yes)) { _, _ ->
                             prefs.blerpEnabled = true
                             val activity = (context as? android.app.Activity)
                                 ?: (context as? android.content.ContextWrapper)?.baseContext as? android.app.Activity

                             if (activity is dev.xacnio.kciktv.mobile.MobilePlayerActivity) {
                                 dismiss()
                                 activity.cachedBlerpFragment = dev.xacnio.kciktv.mobile.BlerpBottomSheetFragment.newInstance(url)
                                 activity.cachedBlerpFragment?.show(activity.supportFragmentManager, "blerp_sheet")
                             }
                         }
                         .setNegativeButton(getString(R.string.no)) { _, _ ->
                             binding.blerpWebView.loadUrl(url)
                         }
                         .show()
                     return true
                 } catch (e: Exception) { }
             }
        }
        return false
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun setupWebView() {
        val webView = binding.blerpWebView
        val url = arguments?.getString("url") ?: "https://kick.com"
        val ignoreBlerpLogic = arguments?.getBoolean("ignoreBlerpLogic") ?: false
        
        if (!ignoreBlerpLogic && handleBlerpUrl(requireContext(), url)) {
            return
        }

        binding.blerpProgress.visibility = View.VISIBLE

        val cookieManager = CookieManager.getInstance()
        cookieManager.setAcceptCookie(true)
        cookieManager.setAcceptThirdPartyCookies(webView, true)

        try {
            val prefs = AppPreferences(requireContext())
            
            // Two formats: legacy `|:|`-separated Set-Cookie headers, or a `name=value; ...` getCookie() snapshot
            val savedCookies = prefs.savedCookies
            if (savedCookies != null) {
                if (savedCookies.contains("|:|")) {
                    val cookieGroups = savedCookies.split("|:|")
                    for (cookieGroup in cookieGroups) {
                        if (cookieGroup.isNotBlank()) {
                            cookieManager.setCookie("https://kick.com", cookieGroup.trim())
                        }
                    }
                } else {
                    val pairs = savedCookies.split(";")
                    for (pair in pairs) {
                        val trimmed = pair.trim()
                        if (trimmed.contains("=")) {
                            cookieManager.setCookie(
                                "https://kick.com",
                                "$trimmed; Domain=.kick.com; Path=/; Secure"
                            )
                        }
                    }
                }
            }
            
            val authToken = prefs.authToken
            if (!authToken.isNullOrEmpty()) {
                val sessionCookie = "kick_session=$authToken; Domain=.kick.com; Path=/; Secure; HttpOnly"
                cookieManager.setCookie("https://kick.com", sessionCookie)
                cookieManager.setCookie("https://kick.com", "session_token=$authToken; Domain=.kick.com; Path=/; Secure")
            }
            
            cookieManager.flush()
            
        } catch (e: Exception) { }

        webView.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            databaseEnabled = true
            mediaPlaybackRequiresUserGesture = true
            // Remote pages must not read local files or other apps' content providers
            allowFileAccess = false
            allowContentAccess = false
            userAgentString = "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Mobile Safari/537.36 OPR/94.0.0.0"
        }

        webView.webViewClient = object : WebViewClient() {
            override fun onPageFinished(view: WebView?, url: String?) {
                if (_binding != null) {
                    binding.blerpProgress.visibility = View.GONE
                    
                    val title = view?.title
                    val pageUrl = view?.url ?: url
                    
                    if (!title.isNullOrEmpty() && pageUrl != null) {
                         binding.sheetTitle.text = title
                         binding.sheetSubtitle.text = android.net.Uri.parse(pageUrl).host
                         
                         if (pageUrl.startsWith("https://")) {
                             binding.sslIcon.visibility = View.VISIBLE
                             binding.sslIcon.setColorFilter(android.graphics.Color.parseColor("#4CAF50"))
                         } else {
                             binding.sslIcon.visibility = View.GONE
                         }
                         
                         binding.subtitleContainer.visibility = View.VISIBLE
                    }
                }
                CookieManager.getInstance().flush() 
            }
            
            override fun shouldOverrideUrlLoading(view: WebView?, request: WebResourceRequest?): Boolean {
                val requestUrl = request?.url?.toString() ?: return false

                if (requestUrl.startsWith("http://") || requestUrl.startsWith("https://")) {
                     if (handleBlerpUrl(view?.context ?: requireContext(), requestUrl)) {
                         return true
                     }
                     return false
                }

                val scheme = request?.url?.scheme?.lowercase()
                if (scheme == null || scheme == "file" || scheme == "content" || scheme == "javascript" || scheme == "data") {
                    return true
                }

                // Custom schemes (e.g. snssdk1233://, intent://)
                try {
                    val parsed = if (scheme == "intent") {
                        android.content.Intent.parseUri(requestUrl, android.content.Intent.URI_INTENT_SCHEME)
                    } else {
                        android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse(requestUrl))
                    }
                    // A page controls this intent: no explicit component, no URI grants, never this app
                    val intent = dev.xacnio.kciktv.shared.util.UrlSafety.sanitizeWebIntent(requireContext(), parsed)
                        ?: return true
                    
                    intent.addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK)
                    
                    val fallbackToMarket = {
                        val pkg = intent.`package`
                        if (!pkg.isNullOrEmpty()) {
                             try {
                                 val marketIntent = android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse("market://details?id=${android.net.Uri.encode(pkg)}"))
                                 marketIntent.addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK)
                                 startActivity(marketIntent)
                             } catch (e2: Exception) {}
                        }
                    }

                    // User click vs. automatic redirect
                    val hitTestResult = view?.hitTestResult
                    val isUserClick = hitTestResult != null && hitTestResult.type != WebView.HitTestResult.UNKNOWN_TYPE
                    
                    if (isUserClick) {
                        try {
                            startActivity(intent)
                        } catch (e: Exception) {
                            fallbackToMarket()
                        }
                    } else {
                        androidx.appcompat.app.AlertDialog.Builder(requireContext())
                            .setTitle(getString(R.string.external_redirect_title))
                            .setMessage(getString(R.string.external_redirect_message))
                            .setPositiveButton(getString(R.string.open)) { _, _ ->
                                try {
                                    startActivity(intent)
                                } catch (e: Exception) {
                                    fallbackToMarket()
                                }
                            }
                            .setNegativeButton(getString(R.string.cancel), null)
                            .show()
                    }
                    return true 
                } catch (e: Exception) {
                    return true 
                }
            }
        }
        
        val headers = HashMap<String, String>()
        headers["Accept-Language"] = java.util.Locale.getDefault().toLanguageTag()
        webView.loadUrl(url, headers)
    }

    override fun onDismiss(dialog: DialogInterface) {
        super.onDismiss(dialog)
        // CookieManager is global; clearing it here would break WebViewManager's background tasks
    }

    companion object {
        fun newInstance(url: String = "https://kick.com", ignoreBlerpLogic: Boolean = false): InternalBrowserSheet {
            return InternalBrowserSheet().apply {
                arguments = Bundle().apply {
                    putString("url", url)
                    putBoolean("ignoreBlerpLogic", ignoreBlerpLogic)
                }
            }
        }
    }
}
