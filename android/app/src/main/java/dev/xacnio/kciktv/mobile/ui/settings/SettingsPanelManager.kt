package dev.xacnio.kciktv.mobile.ui.settings

import android.content.Intent
import android.content.res.ColorStateList
import android.os.Build
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import android.widget.Toast
import androidx.appcompat.app.AlertDialog
import androidx.core.content.FileProvider
import androidx.core.net.toUri
import androidx.lifecycle.lifecycleScope
import com.google.android.material.bottomsheet.BottomSheetBehavior
import com.google.android.material.bottomsheet.BottomSheetDialog
import dev.xacnio.kciktv.BuildConfig
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.tv.PlayerActivity
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.shared.data.repository.UpdateRepository
import dev.xacnio.kciktv.databinding.ActivityMobilePlayerBinding
import dev.xacnio.kciktv.shared.util.SupportedLanguages
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import dev.xacnio.kciktv.mobile.InternalBrowserSheet
import dev.xacnio.kciktv.shared.ui.font.FontManager
import okhttp3.OkHttpClient
import okhttp3.Request
import java.io.File
import java.io.FileOutputStream

class SettingsPanelManager(
    private val activity: MobilePlayerActivity,
    private val binding: ActivityMobilePlayerBinding,
    private val prefs: AppPreferences,
    private val updateRepository: UpdateRepository
) {
    var isSettingsVisible = false
        private set
    
    private var currentDialog: BottomSheetDialog? = null

    /** One page of the settings sheet: its title and how to fill it. */
    private class Page(val title: String, val build: (LinearLayout) -> Unit, val plain: Boolean = false)

    private val pages = ArrayList<Page>()
    private var pagesFrame: FrameLayout? = null
    private var pageView: View? = null
    private var titleView: TextView? = null
    private var backButton: View? = null
    private var heightAnim: android.animation.ValueAnimator? = null

    /** Categories and details are pages of this one sheet; back (button or gesture) pops a page. */
    fun showSettingsPanel() {
        if (currentDialog?.isShowing == true) return
        val dialog = dev.xacnio.kciktv.mobile.ui.glass.GlassSheet.dialog(activity)
        currentDialog = dialog

        val view = LayoutInflater.from(activity).inflate(R.layout.bottom_sheet_settings_host, null)
        dialog.setContentView(view)
        dialog.behavior.state = BottomSheetBehavior.STATE_EXPANDED
        dialog.behavior.skipCollapsed = true

        pagesFrame = view.findViewById(R.id.settingsPages)
        titleView = view.findViewById(R.id.settingsTitle)
        backButton = view.findViewById<View>(R.id.settingsBack).apply {
            setOnClickListener { popPage() }
        }
        pageView = null
        pages.clear()
        pages.add(Page(activity.getString(R.string.settings), { buildCategories(it) }, plain = true))
        showPage(pages.last(), direction = 0)

        dialog.onBackPressedDispatcher.addCallback(dialog, object : androidx.activity.OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                if (pages.size > 1) popPage() else dialog.dismiss()
            }
        })

        dialog.setOnDismissListener {
            isSettingsVisible = false
            currentDialog = null
            heightAnim?.cancel()
            pages.clear()
            pagesFrame = null
            pageView = null
        }

        dialog.show()
        isSettingsVisible = true
    }

    private fun buildCategories(container: LinearLayout) {
        val view = LayoutInflater.from(activity).inflate(R.layout.bottom_sheet_settings_categories, container, false)
        container.addView(view)
        view.findViewById<View>(R.id.categoryPlayer)?.setOnClickListener { showPlayerSettings() }
        view.findViewById<View>(R.id.categoryAppearance)?.setOnClickListener { showAppearanceSettings() }
        view.findViewById<View>(R.id.categoryThirdParty)?.setOnClickListener { showThirdPartySettings() }
        view.findViewById<View>(R.id.categoryNotifications)?.setOnClickListener { showNotificationSettings() }
        view.findViewById<View>(R.id.categoryApp)?.setOnClickListener { showAppSettings() }
        view.findViewById<View>(R.id.categoryAdvanced)?.setOnClickListener { showAdvancedSettings() }
        // Rows ripple inside the cards' rounded corners.
        view.findViewById<View>(R.id.settingsGroup)?.clipToOutline = true
        view.findViewById<View>(R.id.settingsGroupApp)?.clipToOutline = true
        view.findViewById<TextView>(R.id.settingsAppVersion)?.text = "v${getVersionName()}"
        view.findViewById<View>(R.id.settingsCheckUpdate)?.setOnClickListener { checkForUpdates() }
        if (dev.xacnio.kciktv.BuildConfig.DEBUG) {
            view.findViewById<View>(R.id.dividerDeveloper)?.visibility = View.VISIBLE
            view.findViewById<View>(R.id.categoryDeveloper)?.visibility = View.VISIBLE
            view.findViewById<View>(R.id.categoryDeveloper)?.setOnClickListener { showDeveloperSettings() }
        }
    }

    fun hideSettingsPanel() {
        currentDialog?.dismiss()
        isSettingsVisible = false
    }

    private fun pushPage(page: Page) {
        if (pagesFrame == null) {
            // Opened on its own (no sheet yet): the sheet comes up on the categories first.
            showSettingsPanel()
        }
        pages.add(page)
        showPage(page, direction = 1)
    }

    /** Back one page; the page shown again is built afresh, so it shows changed values. */
    private fun popPage() {
        if (pages.size <= 1) return
        pages.removeAt(pages.size - 1)
        showPage(pages.last(), direction = -1)
    }

    /** Fills the current page again (after a value on it changed), keeping its scroll. */
    private fun rebuildTop() {
        val page = pages.lastOrNull() ?: return
        val scroll = (pageView as? androidx.core.widget.NestedScrollView)?.scrollY ?: 0
        showPage(page, direction = 0, keepScroll = scroll)
    }

    private fun createPageView(page: Page): androidx.core.widget.NestedScrollView {
        val density = activity.resources.displayMetrics.density
        val scroll = androidx.core.widget.NestedScrollView(activity).apply {
            isFillViewport = true
            overScrollMode = View.OVER_SCROLL_NEVER
            isVerticalScrollBarEnabled = false
        }
        val outer = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, (4 * density).toInt(), 0, (8 * density).toInt())
        }
        scroll.addView(outer, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT))
        if (page.plain) {
            page.build(outer)
        } else {
            val card = LinearLayout(activity).apply {
                orientation = LinearLayout.VERTICAL
                setBackgroundResource(R.drawable.bg_settings_group)
                clipToOutline = true
            }
            outer.addView(card, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                marginStart = (16 * density).toInt()
                marginEnd = (16 * density).toInt()
            })
            page.build(card)
        }
        return scroll
    }

    /** [direction]: 1 slides in from the end, -1 back from the start, 0 in place. */
    private fun showPage(page: Page, direction: Int, keepScroll: Int = 0) {
        val frame = pagesFrame ?: return
        val old = pageView
        val new = createPageView(page)
        pageView = new
        frame.addView(new, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT))

        val dm = activity.resources.displayMetrics
        val width = (frame.width.takeIf { it > 0 } ?: dm.widthPixels)
        // One fixed height for every page, so the sheet never changes size; long pages scroll.
        val target = (dm.heightPixels * 0.68f).toInt()
        new.layoutParams = new.layoutParams.apply { height = target }
        if (keepScroll > 0) new.post { new.scrollTo(0, keepScroll) }

        titleView?.let { t ->
            if (t.text != page.title) {
                if (direction == 0 && old == null) {
                    t.text = page.title
                } else {
                    t.animate().alpha(0f).setDuration(90L).withEndAction {
                        t.text = page.title
                        t.animate().alpha(1f).setDuration(160L).start()
                    }.start()
                }
            }
        }
        backButton?.let { b ->
            val show = pages.size > 1
            if (show && b.visibility != View.VISIBLE) {
                b.visibility = View.VISIBLE
                b.animate().alpha(1f).setDuration(180L).start()
            } else if (!show && b.visibility == View.VISIBLE) {
                b.animate().alpha(0f).setDuration(150L).withEndAction { b.visibility = View.INVISIBLE }.start()
            }
        }

        if (frame.layoutParams.height != target) {
            frame.layoutParams = frame.layoutParams.apply { height = target }
        }
        if (old == null) return

        val ease = android.view.animation.PathInterpolator(0.2f, 0f, 0f, 1f)
        val slide = width * 0.28f
        if (direction == 0) {
            new.alpha = 0f
            new.animate().alpha(1f).setDuration(160L).setInterpolator(ease).start()
            old.animate().alpha(0f).setDuration(120L).withEndAction { frame.removeView(old) }.start()
        } else {
            new.translationX = slide * direction
            new.alpha = 0f
            new.animate().translationX(0f).alpha(1f).setDuration(300L).setInterpolator(ease).start()
            old.animate().translationX(-slide * direction).alpha(0f).setDuration(240L).setInterpolator(ease)
                .withEndAction { frame.removeView(old) }.start()
        }

    }

    /** Picking runs [onPick] and returns to the previous page, rebuilt with the new value. */
    private fun pushChoicePage(title: String, options: Array<String>, currentIndex: Int, onPick: (Int) -> Unit) {
        pushPage(Page(title, { container ->
            options.forEachIndexed { index, label ->
                separate(container, insetDp = 18)
                val row = android.widget.CheckedTextView(activity).apply {
                    tag = ROW_TAG
                    text = label
                    textSize = 15f
                    setTextColor(android.graphics.Color.WHITE)
                    gravity = android.view.Gravity.CENTER_VERTICAL
                    val d = activity.resources.displayMetrics.density
                    setPadding((18 * d).toInt(), (16 * d).toInt(), (16 * d).toInt(), (16 * d).toInt())
                    minimumHeight = (56 * d).toInt()
                    minHeight = (56 * d).toInt()
                    setBackgroundResource(R.drawable.bg_item_ripple)
                    checkMarkDrawable = androidx.core.content.ContextCompat.getDrawable(activity, R.drawable.ic_check_checked)
                    isChecked = index == currentIndex
                    setOnClickListener {
                        onPick(index)
                        if (currentDialog?.isShowing == true) popPage()
                    }
                }
                container.addView(row, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
            }
        }))
    }

    private fun showPlayerSettings() {
        showDetailSheet(activity.getString(R.string.settings_category_player), accent = 0xFF53FC18.toInt()) { container ->
            addSettingItem(container, R.drawable.ic_hd, 
                activity.getString(R.string.setting_mobile_quality),
                getQualityLimitValue()) {
                showQualityLimitDialog()
            }
            
            addToggleSetting(container, R.drawable.ic_tune,
                activity.getString(R.string.setting_dynamic_quality),
                activity.getString(R.string.dynamic_quality_desc),
                prefs.dynamicQualityEnabled) { isEnabled ->
                prefs.dynamicQualityEnabled = isEnabled
            }
            
            addToggleSetting(container, R.drawable.ic_headphones,
                activity.getString(R.string.setting_background_audio),
                if (prefs.backgroundAudioEnabled) activity.getString(R.string.on) else activity.getString(R.string.off),
                prefs.backgroundAudioEnabled) { isEnabled ->
                prefs.backgroundAudioEnabled = isEnabled
            }

            // Also in the chat's own settings
            addToggleSetting(container, R.drawable.ic_nav_chats,
                activity.getString(R.string.setting_chat_auto_fold),
                activity.getString(R.string.setting_chat_auto_fold_subtitle),
                prefs.chatAutoFoldInput) { isEnabled ->
                prefs.chatAutoFoldInput = isEnabled
                activity.chatDock.autoFold = isEnabled
            }
        }
    }
    
    private fun showAppearanceSettings() {
        showDetailSheet(activity.getString(R.string.settings_category_appearance), accent = 0xFFB79CFF.toInt()) { container ->
            addSettingItem(container, R.drawable.ic_language,
                activity.getString(R.string.setting_app_language),
                getAppLanguageValue()) {
                showAppLanguageDialog()
            }

            addSettingItem(container, R.drawable.ic_text_fields,
                activity.getString(R.string.setting_app_font),
                getAppFontValue()) {
                showFontPickerSheet()
            }

            addToggleSetting(container, R.drawable.ic_set_layers,
                activity.getString(R.string.setting_glass_effects),
                activity.getString(R.string.setting_glass_effects_desc),
                prefs.glassEffectsEnabled) { isEnabled ->
                prefs.glassEffectsEnabled = isEnabled
                activity.applyGlassPreference()
            }

            addToggleSetting(container, R.drawable.ic_tune,
                activity.getString(R.string.setting_reduce_animations),
                activity.getString(R.string.setting_reduce_animations_desc),
                prefs.reduceAnimations) { isEnabled ->
                prefs.reduceAnimations = isEnabled
                dev.xacnio.kciktv.mobile.ui.motion.Motion.userReduced = isEnabled
            }
        }
    }
    
    private fun showThirdPartySettings() {
        showDetailSheet(activity.getString(R.string.settings_category_third_party), accent = 0xFFFFB547.toInt()) { container ->
            addToggleSetting(container, R.drawable.ic_blerp,
                activity.getString(R.string.blerp_title),
                activity.getString(R.string.blerp_desc),
                prefs.blerpEnabled) { isEnabled ->
                prefs.blerpEnabled = isEnabled
                if (isEnabled && !activity.currentBlerpUrl.isNullOrEmpty()) {
                    binding.blerpButtonContainer.visibility = View.VISIBLE
                    activity.ensureBlerpEarnTicker()
                } else {
                    binding.blerpButtonContainer.visibility = View.GONE
                    activity.stopBlerpEarnTicker()
                }
            }
        }
    }
    
    /** Background connection, mention and go-live notifications, and the battery optimization they need. */
    private fun showNotificationSettings() {
        showDetailSheet(activity.getString(R.string.settings_category_notifications), accent = 0xFFFFB547.toInt()) { container ->
            addToggleSetting(container, R.drawable.ic_nav_chats,
                activity.getString(R.string.setting_background_chats),
                activity.getString(R.string.setting_background_chats_desc),
                prefs.backgroundChats) { on ->
                prefs.backgroundChats = on
                if (on) {
                    askNotificationPermission()
                    if (batteryOptimized()) showBatteryOptimizationDialog()
                }
                dev.xacnio.kciktv.shared.chats.ChatsHub.onSettingsChanged()
            }

            addToggleSetting(container, R.drawable.ic_live,
                activity.getString(R.string.setting_notify_go_live),
                activity.getString(R.string.setting_notify_go_live_desc),
                prefs.notifyGoLive) { on ->
                prefs.notifyGoLive = on
                if (on) askNotificationPermission()
                dev.xacnio.kciktv.shared.chats.ChatsHub.onSettingsChanged()
            }

            addToggleSetting(container, R.drawable.ic_mentions,
                activity.getString(R.string.setting_notify_mentions),
                activity.getString(R.string.setting_notify_mentions_desc),
                prefs.notifyOnMentions) { on ->
                prefs.notifyOnMentions = on
                if (on) askNotificationPermission()
            }

            if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.M) {
                addSettingItem(container, R.drawable.ic_battery_saver,
                    activity.getString(R.string.setting_battery_opt), batteryStatusText()) {
                    if (batteryOptimized()) showBatteryOptimizationDialog() else openBatterySettings()
                }
                // Back from the system's dialog: the row tells the new state.
                val row = container.getChildAt(container.childCount - 1)
                val status = row?.findViewById<TextView>(R.id.settingSubtitle)
                row?.viewTreeObserver?.addOnWindowFocusChangeListener { focused ->
                    if (focused) status?.text = batteryStatusText()
                }
            }
        }
    }

    private fun batteryOptimized(): Boolean {
        if (android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.M) return false
        val pm = activity.getSystemService(android.content.Context.POWER_SERVICE) as android.os.PowerManager
        return !pm.isIgnoringBatteryOptimizations(activity.packageName)
    }

    private fun batteryStatusText(): String = activity.getString(
        if (batteryOptimized()) R.string.setting_battery_opt_on else R.string.setting_battery_opt_off
    )

    private fun askNotificationPermission() {
        if (android.os.Build.VERSION.SDK_INT >= 33 &&
            activity.checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
            activity.requestPermissions(arrayOf(android.Manifest.permission.POST_NOTIFICATIONS), 101)
        } else if (!androidx.core.app.NotificationManagerCompat.from(activity).areNotificationsEnabled()) {
            android.widget.Toast.makeText(activity, R.string.notif_permission_off, android.widget.Toast.LENGTH_SHORT).show()
        }
    }

    /** Says why first, then asks Android to let the app off battery optimization. */
    private fun showBatteryOptimizationDialog() {
        androidx.appcompat.app.AlertDialog.Builder(activity)
            .setTitle(R.string.battery_opt_dialog_title)
            .setMessage(R.string.battery_opt_dialog_body)
            .setPositiveButton(R.string.battery_opt_continue) { _, _ -> requestIgnoreBatteryOptimizations() }
            .setNegativeButton(R.string.cancel, null)
            .show()
    }

    @android.annotation.SuppressLint("BatteryLife")
    private fun requestIgnoreBatteryOptimizations() {
        if (android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.M) return
        try {
            activity.startActivity(
                Intent(android.provider.Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS)
                    .setData(android.net.Uri.parse("package:${activity.packageName}"))
            )
        } catch (_: Exception) {
            openBatterySettings()
        }
    }

    private fun openBatterySettings() {
        if (android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.M) return
        runCatching {
            activity.startActivity(Intent(android.provider.Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
        }
    }

    private fun showAppSettings() {
        showDetailSheet(activity.getString(R.string.settings_category_app), accent = 0xFF5AB4FF.toInt()) { container ->
            addSettingItem(container, R.drawable.ic_tv,
                activity.getString(R.string.switch_to_tv_ui), null) {
                prefs.uiMode = "tv"
                val intent = Intent(activity, PlayerActivity::class.java)
                activity.startActivity(intent)
                activity.finish()
            }
      
            addToggleSetting(container, R.drawable.ic_app_logo,
                activity.getString(R.string.setting_splash),
                activity.getString(R.string.setting_splash_desc),
                prefs.splashEnabled) { isEnabled ->
                prefs.splashEnabled = isEnabled
            }

            addToggleSetting(container, R.drawable.ic_update,
                activity.getString(R.string.setting_auto_update),
                activity.getString(R.string.setting_auto_update_desc),
                prefs.autoUpdateEnabled) { isEnabled ->
                prefs.autoUpdateEnabled = isEnabled
            }

            val channelSubtitle = if (prefs.updateChannel == "beta") 
                activity.getString(R.string.beta) 
            else 
                activity.getString(R.string.stable)
                
            addSettingItem(container, R.drawable.ic_set_branch,
                activity.getString(R.string.setting_update_channel),
                channelSubtitle) {
                showUpdateChannelDialog()
            }

            addSettingItem(container, R.drawable.ic_update,
                activity.getString(R.string.check_update), null) {
                checkForUpdates()
            }
            
            addSettingItem(container, R.drawable.ic_sparkle,
                activity.getString(R.string.setting_whats_new), null) {
                WhatsNewSheetManager(activity, updateRepository).show()
            }
            
            addToggleSetting(container, R.drawable.ic_shield,
                activity.getString(R.string.setting_analytics),
                activity.getString(R.string.setting_analytics_desc),
                prefs.analyticsEnabled) { isEnabled ->
                prefs.analyticsEnabled = isEnabled
                dev.xacnio.kciktv.shared.analytics.AnalyticsManager.getInstance(activity).setAnalyticsEnabled(isEnabled)
            }

            addSettingItem(container, R.drawable.ic_security,
                activity.getString(R.string.privacy_policy), null) {
                val policyUrl = "https://xacnio.github.io/kcik-tv-app/#/privacy"
                dev.xacnio.kciktv.mobile.InternalBrowserSheet.newInstance(policyUrl).show(activity.supportFragmentManager, "PrivacyPolicy")
                hideSettingsPanel()
            }
            
            addSettingItem(container, R.drawable.ic_info,
                activity.getString(R.string.setting_about),
                "v${getVersionName()}") {
                activity.showAboutDialog()
            }
        }
    }

    private fun showAdvancedSettings() {
        showDetailSheet(activity.getString(R.string.settings_category_advanced), accent = 0xFFC7CBD3.toInt()) { container ->
            addSettingItem(container, R.drawable.ic_globe,
                activity.getString(R.string.settings_kick_webview),
                activity.getString(R.string.settings_kick_webview_desc)) {
                
                val sheet = dev.xacnio.kciktv.mobile.InternalBrowserSheet.newInstance()
                sheet.show(activity.supportFragmentManager, "InternalBrowserSheet")
                hideSettingsPanel()
            }

            addSettingItem(container, R.drawable.ic_link,
                activity.getString(R.string.settings_trusted_domains),
                activity.getString(R.string.trusted_domains_count, prefs.trustedDomains.size)) {
                showTrustedDomainsSheet()
            }
            
            addSettingItem(container, R.drawable.ic_delete,
                activity.getString(R.string.settings_clear_cache),
                activity.getString(R.string.settings_clear_cache_desc)) {
                clearAppCache()
            }
            
            addSettingItem(container, R.drawable.ic_logout,
                activity.getString(R.string.settings_clear_blerp_auth),
                activity.getString(R.string.settings_clear_blerp_auth_desc)) {
                clearBlerpAuth()
            }

            addSettingItem(container, R.drawable.ic_security,
                activity.getString(R.string.settings_proxy),
                getProxyStatusValue()) {
                showProxySettingsSheet()
            }
        }
    }

    private fun getProxyStatusValue(): String {
        if (prefs.proxyType == dev.xacnio.kciktv.shared.data.api.ProxyConfig.TYPE_WIREGUARD) {
            val conf = prefs.wireGuardConf
            if (!prefs.proxyEnabled || conf.isNullOrBlank()) return activity.getString(R.string.proxy_status_disabled)
            val endpoint = dev.xacnio.kciktv.shared.data.api.WireGuardProxy.check(conf).getOrNull()?.endpoint
            return listOfNotNull("WireGuard", endpoint).joinToString(" · ")
        }
        return if (prefs.proxyEnabled && prefs.proxyHost.isNotBlank() && prefs.proxyPort in 1..65535) {
            val typeLabel = if (prefs.proxyType == dev.xacnio.kciktv.shared.data.api.ProxyConfig.TYPE_SOCKS5) "SOCKS5" else "HTTP"
            activity.getString(R.string.proxy_status_enabled, typeLabel, prefs.proxyHost, prefs.proxyPort)
        } else {
            activity.getString(R.string.proxy_status_disabled)
        }
    }

    private fun refreshProxySheet() {
        rebuildTop()
    }

    private fun showProxySettingsSheet() {
        showDetailSheet(activity.getString(R.string.settings_proxy), accent = 0xFFC7CBD3.toInt()) { container ->
            addToggleSetting(container, R.drawable.ic_security,
                activity.getString(R.string.proxy_enable),
                activity.getString(R.string.proxy_enable_desc),
                prefs.proxyEnabled) { isEnabled ->
                prefs.proxyEnabled = isEnabled
                dev.xacnio.kciktv.shared.data.api.RetrofitClient.refreshProxy(prefs)
            }

            val isWireGuard = prefs.proxyType == dev.xacnio.kciktv.shared.data.api.ProxyConfig.TYPE_WIREGUARD
            val typeLabel = when (prefs.proxyType) {
                dev.xacnio.kciktv.shared.data.api.ProxyConfig.TYPE_SOCKS5 -> activity.getString(R.string.proxy_protocol_socks5)
                dev.xacnio.kciktv.shared.data.api.ProxyConfig.TYPE_WIREGUARD -> "WireGuard"
                else -> activity.getString(R.string.proxy_protocol_http)
            }

            addSettingItem(container, R.drawable.ic_set_swap,
                activity.getString(R.string.proxy_protocol),
                typeLabel) {
                showProxyProtocolDialog()
            }

            val scopeLabel = if (prefs.proxyScope == dev.xacnio.kciktv.shared.data.api.ProxyConfig.SCOPE_ALL)
                activity.getString(R.string.proxy_scope_all)
            else
                activity.getString(R.string.proxy_scope_critical)

            addSettingItem(container, R.drawable.ic_set_filter,
                activity.getString(R.string.proxy_scope),
                scopeLabel) {
                showProxyScopeDialog()
            }

            TextView(activity).apply {
                text = activity.getString(R.string.proxy_scope_desc)
                textSize = 12f
                setTextColor(0xFF8C9099.toInt())
                setLineSpacing(1.5f * activity.resources.displayMetrics.density, 1f)
                val density = activity.resources.displayMetrics.density
                setPadding((64 * density).toInt(), 0, (16 * density).toInt(), (12 * density).toInt())
                container.addView(this)
            }

            if (isWireGuard) {
                addWireGuardRows(container)
            } else {
            addSettingItem(container, R.drawable.ic_set_dns,
                activity.getString(R.string.proxy_host),
                prefs.proxyHost.ifBlank { activity.getString(R.string.proxy_not_set) }) {
                showProxyTextInputDialog(
                    title = activity.getString(R.string.proxy_host),
                    hint = activity.getString(R.string.proxy_host_hint),
                    initialValue = prefs.proxyHost,
                    isPassword = false
                ) { value ->
                    val host = value.trim()
                        .removePrefix("http://")
                        .removePrefix("https://")
                        .removePrefix("socks5://")
                        .trimEnd('/')
                    if (host.isBlank()) {
                        Toast.makeText(activity, R.string.proxy_invalid_host, Toast.LENGTH_SHORT).show()
                        return@showProxyTextInputDialog
                    }
                    prefs.proxyHost = host
                    dev.xacnio.kciktv.shared.data.api.RetrofitClient.refreshProxy(prefs)
                    refreshProxySheet()
                }
            }

            addSettingItem(container, R.drawable.ic_set_tag,
                activity.getString(R.string.proxy_port),
                if (prefs.proxyPort in 1..65535) prefs.proxyPort.toString() else activity.getString(R.string.proxy_not_set)) {
                showProxyTextInputDialog(
                    title = activity.getString(R.string.proxy_port),
                    hint = activity.getString(R.string.proxy_port_hint),
                    initialValue = if (prefs.proxyPort > 0) prefs.proxyPort.toString() else "",
                    isPassword = false,
                    isNumeric = true
                ) { value ->
                    val port = value.trim().toIntOrNull()
                    if (port == null || port !in 1..65535) {
                        Toast.makeText(activity, R.string.proxy_invalid_port, Toast.LENGTH_SHORT).show()
                        return@showProxyTextInputDialog
                    }
                    prefs.proxyPort = port
                    dev.xacnio.kciktv.shared.data.api.RetrofitClient.refreshProxy(prefs)
                    refreshProxySheet()
                }
            }

            addSettingItem(container, R.drawable.ic_person,
                activity.getString(R.string.proxy_username),
                prefs.proxyUsername?.takeIf { it.isNotBlank() } ?: activity.getString(R.string.proxy_username_desc)) {
                showProxyTextInputDialog(
                    title = activity.getString(R.string.proxy_username),
                    hint = activity.getString(R.string.proxy_username),
                    initialValue = prefs.proxyUsername ?: "",
                    isPassword = false
                ) { value ->
                    prefs.proxyUsername = value.trim().ifBlank { null }
                    dev.xacnio.kciktv.shared.data.api.RetrofitClient.refreshProxy(prefs)
                    refreshProxySheet()
                }
            }

            addSettingItem(container, R.drawable.ic_set_key,
                activity.getString(R.string.proxy_password),
                if (!prefs.proxyPassword.isNullOrBlank()) activity.getString(R.string.proxy_password_set) else activity.getString(R.string.proxy_password_desc)) {
                showProxyTextInputDialog(
                    title = activity.getString(R.string.proxy_password),
                    hint = activity.getString(R.string.proxy_password),
                    initialValue = prefs.proxyPassword ?: "",
                    isPassword = true
                ) { value ->
                    prefs.proxyPassword = value.ifBlank { null }
                    dev.xacnio.kciktv.shared.data.api.RetrofitClient.refreshProxy(prefs)
                    refreshProxySheet()
                }
            }
            }

            addSettingItem(container, R.drawable.ic_set_speed,
                activity.getString(R.string.proxy_test),
                null) {
                testProxyConnection()
            }
        }
    }

    /** WireGuard's rows in the proxy sheet: its configuration (pick, paste, remove) and its state. */
    private fun addWireGuardRows(container: LinearLayout) {
        val conf = prefs.wireGuardConf
        val summary = conf?.let { dev.xacnio.kciktv.shared.data.api.WireGuardProxy.check(it).getOrNull() }
        val confLabel = if (summary == null) {
            activity.getString(R.string.wireguard_none)
        } else {
            listOfNotNull(prefs.wireGuardName, summary.endpoint).joinToString(" · ")
        }
        addSettingItem(container, R.drawable.ic_lock, activity.getString(R.string.wireguard_conf), confLabel) {
            val options = mutableListOf(activity.getString(R.string.wireguard_pick), activity.getString(R.string.wireguard_paste))
            if (conf != null) options += activity.getString(R.string.wireguard_remove)
            pushChoicePage(activity.getString(R.string.wireguard_conf), options.toTypedArray(), -1) { which ->
                when (which) {
                    0 -> {
                        activity.onWireGuardConfPicked = { uri -> uri?.let { importWireGuardConf(it) } }
                        runCatching { activity.wireGuardConfPicker.launch(arrayOf("*/*")) }
                    }
                    1 -> showWireGuardPasteDialog()
                    2 -> {
                        prefs.wireGuardConf = null
                        prefs.wireGuardName = null
                        dev.xacnio.kciktv.shared.data.api.RetrofitClient.refreshProxy(prefs)
                    }
                }
            }
        }

        TextView(activity).apply {
            text = activity.getString(R.string.wireguard_conf_hint)
            textSize = 12f
            setTextColor(0xFF8C9099.toInt())
            setLineSpacing(1.5f * activity.resources.displayMetrics.density, 1f)
            val density = activity.resources.displayMetrics.density
            setPadding((64 * density).toInt(), 0, (16 * density).toInt(), (12 * density).toInt())
            container.addView(this)
        }

        // State (tap: read again).
        addSettingItem(container, R.drawable.ic_set_wifi, activity.getString(R.string.wireguard_status), wireGuardStatusText()) {
            refreshProxySheet()
        }
    }

    private fun wireGuardStatusText(): String {
        if (!prefs.proxyEnabled || prefs.wireGuardConf.isNullOrBlank()) return activity.getString(R.string.wireguard_off)
        val st = dev.xacnio.kciktv.shared.data.api.WireGuardProxy.status()
        val failed = dev.xacnio.kciktv.shared.data.api.WireGuardProxy.error ?: (if (st != null && !st.running) st.error else null)
        return when {
            st == null || !st.running -> failed?.let { activity.getString(R.string.wireguard_failed, it) }
                ?: activity.getString(R.string.wireguard_connecting)
            st.handshakeDone -> {
                val parts = mutableListOf(activity.getString(R.string.wireguard_connected))
                st.sinceHandshakeSecs?.let { parts += activity.getString(R.string.wireguard_handshake_ago, it.toInt()) }
                val down = android.text.format.Formatter.formatShortFileSize(activity, st.rxBytes.toLong())
                val up = android.text.format.Formatter.formatShortFileSize(activity, st.txBytes.toLong())
                parts += "↓ $down  ↑ $up"
                parts.joinToString(" · ")
            }
            else -> activity.getString(R.string.wireguard_connecting)
        }
    }

    /** Keeps a `.conf` text (encrypted) once it reads as a usable configuration. */
    private fun saveWireGuardConf(text: String, name: String?) {
        val check = dev.xacnio.kciktv.shared.data.api.WireGuardProxy.check(text)
        val err = check.exceptionOrNull()
        if (err != null) {
            Toast.makeText(activity, activity.getString(R.string.wireguard_bad_conf, err.message ?: ""), Toast.LENGTH_LONG).show()
            return
        }
        prefs.wireGuardConf = text
        prefs.wireGuardName = name
        dev.xacnio.kciktv.shared.data.api.RetrofitClient.refreshProxy(prefs)
        Toast.makeText(activity, R.string.wireguard_imported, Toast.LENGTH_SHORT).show()
        refreshProxySheet()
    }

    private fun importWireGuardConf(uri: android.net.Uri) {
        activity.lifecycleScope.launch(Dispatchers.IO) {
            // A real one is well under 1 KB.
            val text = runCatching {
                activity.contentResolver.openInputStream(uri)?.use { input ->
                    val bytes = ByteArray(64 * 1024)
                    var n = 0
                    while (n < bytes.size) {
                        val r = input.read(bytes, n, bytes.size - n)
                        if (r < 0) break
                        n += r
                    }
                    String(bytes, 0, n, Charsets.UTF_8)
                }
            }.getOrNull()
            val name = runCatching {
                activity.contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                    if (c.moveToFirst()) c.getString(0) else null
                }
            }.getOrNull()
            withContext(Dispatchers.Main) {
                if (text.isNullOrBlank()) {
                    Toast.makeText(activity, activity.getString(R.string.wireguard_bad_conf, ""), Toast.LENGTH_LONG).show()
                } else {
                    saveWireGuardConf(text, name)
                }
            }
        }
    }

    private fun showWireGuardPasteDialog() {
        val density = activity.resources.displayMetrics.density
        val frame = FrameLayout(activity).apply {
            setPadding((24 * density).toInt(), (16 * density).toInt(), (24 * density).toInt(), 0)
        }
        val edit = android.widget.EditText(activity).apply {
            hint = "[Interface]\nPrivateKey = …\n\n[Peer]\n…"
            minLines = 6
            maxLines = 12
            gravity = android.view.Gravity.TOP or android.view.Gravity.START
            typeface = android.graphics.Typeface.MONOSPACE
            textSize = 12f
            inputType = android.text.InputType.TYPE_CLASS_TEXT or android.text.InputType.TYPE_TEXT_FLAG_MULTI_LINE or
                android.text.InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS or android.text.InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
            isHorizontalScrollBarEnabled = true
            setHorizontallyScrolling(false)
        }
        frame.addView(edit)
        AlertDialog.Builder(activity)
            .setTitle(R.string.wireguard_paste)
            .setView(frame)
            .setPositiveButton(R.string.confirm) { dialog, _ ->
                val text = edit.text.toString()
                dialog.dismiss()
                if (text.isNotBlank()) saveWireGuardConf(text, null)
            }
            .setNegativeButton(R.string.cancel, null)
            .show()
    }

    private fun testProxyConnection() {
        if (prefs.proxyType == dev.xacnio.kciktv.shared.data.api.ProxyConfig.TYPE_WIREGUARD) {
            testWireGuardConnection()
            return
        }
        val host = prefs.proxyHost.trim()
        val port = prefs.proxyPort
        if (host.isBlank() || port !in 1..65535) {
            Toast.makeText(activity, R.string.proxy_invalid_host, Toast.LENGTH_SHORT).show()
            return
        }

        Toast.makeText(activity, R.string.proxy_testing, Toast.LENGTH_SHORT).show()

        activity.lifecycleScope.launch(Dispatchers.IO) {
            val proxyType = if (prefs.proxyType == dev.xacnio.kciktv.shared.data.api.ProxyConfig.TYPE_SOCKS5) {
                java.net.Proxy.Type.SOCKS
            } else {
                java.net.Proxy.Type.HTTP
            }
            val proxy = java.net.Proxy(proxyType, java.net.InetSocketAddress.createUnresolved(host, port))
            val testClient = dev.xacnio.kciktv.shared.data.api.RetrofitClient.buildProxyTestClient(proxy)

            val startTime = System.currentTimeMillis()
            try {
                val request = Request.Builder()
                    .url("https://kick.com/")
                    .head()
                    .build()
                testClient.newCall(request).execute().use { response ->
                    val elapsedMs = System.currentTimeMillis() - startTime
                    withContext(Dispatchers.Main) {
                        if (response.isSuccessful || response.code in 200..499) {
                            Toast.makeText(activity, activity.getString(R.string.proxy_test_success, elapsedMs), Toast.LENGTH_LONG).show()
                        } else {
                            Toast.makeText(activity, activity.getString(R.string.proxy_test_failed, "HTTP ${response.code}"), Toast.LENGTH_LONG).show()
                        }
                    }
                }
            } catch (e: Exception) {
                withContext(Dispatchers.Main) {
                    Toast.makeText(activity, activity.getString(R.string.proxy_test_failed, e.message ?: e.javaClass.simpleName), Toast.LENGTH_LONG).show()
                }
            } finally {
                testClient.connectionPool.evictAll()
                testClient.dispatcher.executorService.shutdown()
            }
        }
    }

    /** Starts the tunnel (also before the proxy is turned on) and reaches kick.com through it. */
    private fun testWireGuardConnection() {
        val conf = prefs.wireGuardConf
        if (conf.isNullOrBlank()) {
            Toast.makeText(activity, R.string.wireguard_none, Toast.LENGTH_SHORT).show()
            return
        }
        Toast.makeText(activity, R.string.proxy_testing, Toast.LENGTH_SHORT).show()
        activity.lifecycleScope.launch(Dispatchers.IO) {
            val started = System.currentTimeMillis()
            val result = runCatching {
                val port = uniffi.kciktv_mobile.wireguardStart(conf).toInt()
                val proxy = java.net.Proxy(
                    java.net.Proxy.Type.SOCKS,
                    java.net.InetSocketAddress(java.net.InetAddress.getLoopbackAddress(), port),
                )
                val client = dev.xacnio.kciktv.shared.data.api.RetrofitClient.buildProxyTestClient(proxy)
                try {
                    client.newCall(Request.Builder().url("https://kick.com/").head().build()).execute().use { it.code }
                } finally {
                    client.connectionPool.evictAll()
                    client.dispatcher.executorService.shutdown()
                }
            }
            // A tunnel started only for the test doesn't stay up.
            if (!(prefs.proxyEnabled && prefs.proxyType == dev.xacnio.kciktv.shared.data.api.ProxyConfig.TYPE_WIREGUARD)) {
                runCatching { uniffi.kciktv_mobile.wireguardStop() }
            }
            val elapsedMs = System.currentTimeMillis() - started
            withContext(Dispatchers.Main) {
                val code = result.getOrNull()
                val msg = when {
                    code != null && code in 200..499 -> activity.getString(R.string.proxy_test_success, elapsedMs)
                    code != null -> activity.getString(R.string.proxy_test_failed, "HTTP $code")
                    else -> activity.getString(R.string.proxy_test_failed, result.exceptionOrNull()?.message ?: "?")
                }
                Toast.makeText(activity, msg, Toast.LENGTH_LONG).show()
                refreshProxySheet()
            }
        }
    }

    private fun showProxyProtocolDialog() {
        val options = arrayOf(
            activity.getString(R.string.proxy_protocol_socks5),
            activity.getString(R.string.proxy_protocol_http),
            "WireGuard"
        )
        val values = arrayOf(
            dev.xacnio.kciktv.shared.data.api.ProxyConfig.TYPE_SOCKS5,
            dev.xacnio.kciktv.shared.data.api.ProxyConfig.TYPE_HTTP,
            dev.xacnio.kciktv.shared.data.api.ProxyConfig.TYPE_WIREGUARD
        )
        val currentIndex = values.indexOf(prefs.proxyType).takeIf { it >= 0 } ?: 0

        pushChoicePage(activity.getString(R.string.proxy_protocol), options, currentIndex) { which ->
                prefs.proxyType = values[which]
                dev.xacnio.kciktv.shared.data.api.RetrofitClient.refreshProxy(prefs)
        }
    }

    private fun showProxyScopeDialog() {
        val options = arrayOf(
            activity.getString(R.string.proxy_scope_critical),
            activity.getString(R.string.proxy_scope_all)
        )
        val values = arrayOf(
            dev.xacnio.kciktv.shared.data.api.ProxyConfig.SCOPE_CRITICAL,
            dev.xacnio.kciktv.shared.data.api.ProxyConfig.SCOPE_ALL
        )
        val currentIndex = values.indexOf(prefs.proxyScope).takeIf { it >= 0 } ?: 0

        pushChoicePage(activity.getString(R.string.proxy_scope), options, currentIndex) { which ->
                prefs.proxyScope = values[which]
                dev.xacnio.kciktv.shared.data.api.RetrofitClient.refreshProxy(prefs)
        }
    }

    private fun showProxyTextInputDialog(
        title: String,
        hint: String,
        initialValue: String,
        isPassword: Boolean,
        isNumeric: Boolean = false,
        onSave: (String) -> Unit
    ) {
        val inputLayout = FrameLayout(activity).apply {
            setPadding(
                (24 * activity.resources.displayMetrics.density).toInt(),
                (16 * activity.resources.displayMetrics.density).toInt(),
                (24 * activity.resources.displayMetrics.density).toInt(),
                0
            )
        }
        val editText = android.widget.EditText(activity).apply {
            this.hint = hint
            setText(initialValue)
            setSingleLine(true)
            inputType = when {
                isPassword -> android.text.InputType.TYPE_CLASS_TEXT or android.text.InputType.TYPE_TEXT_VARIATION_PASSWORD
                isNumeric -> android.text.InputType.TYPE_CLASS_NUMBER
                else -> android.text.InputType.TYPE_TEXT_VARIATION_URI
            }
            setSelection(text.length)
        }
        inputLayout.addView(editText)

        AlertDialog.Builder(activity)
            .setTitle(title)
            .setView(inputLayout)
            .setPositiveButton(R.string.confirm) { dialog, _ ->
                onSave(editText.text.toString())
                dialog.dismiss()
            }
            .setNegativeButton(R.string.cancel, null)
            .show()
    }

    private fun showTrustedDomainsSheet() {
        showDetailSheet(activity.getString(R.string.settings_trusted_domains), accent = 0xFFC7CBD3.toInt()) { container ->
            val domains = prefs.trustedDomains.toSortedSet()

            addSettingItem(container, R.drawable.ic_plus,
                activity.getString(R.string.trusted_domain_add_title),
                activity.getString(R.string.settings_trusted_domains_desc)) {
                showAddDomainDialog()
            }

            addSettingItem(container, R.drawable.ic_restore,
                activity.getString(R.string.trusted_domains_reset),
                null) {
                AlertDialog.Builder(activity)
                    .setTitle(R.string.trusted_domains_reset)
                    .setMessage(R.string.trusted_domains_reset_confirm)
                    .setPositiveButton(R.string.confirm) { dialog, _ ->
                        prefs.resetTrustedDomains()
                        Toast.makeText(activity, R.string.trusted_domains_reset_done, Toast.LENGTH_SHORT).show()
                        dialog.dismiss()
                        rebuildTop()
                    }
                    .setNegativeButton(R.string.cancel, null)
                    .show()
            }

            val divider = android.view.View(activity).apply {
                layoutParams = LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    (1 * activity.resources.displayMetrics.density).toInt()
                ).apply {
                    topMargin = (8 * activity.resources.displayMetrics.density).toInt()
                    bottomMargin = (8 * activity.resources.displayMetrics.density).toInt()
                    marginStart = (16 * activity.resources.displayMetrics.density).toInt()
                    marginEnd = (16 * activity.resources.displayMetrics.density).toInt()
                }
                setBackgroundColor(0x33FFFFFF)
            }

            for (domain in domains) {
                addSettingItem(container, R.drawable.ic_globe,
                    domain,
                    null) {
                    AlertDialog.Builder(activity)
                        .setTitle(R.string.remove)
                        .setMessage(activity.getString(R.string.trusted_domain_remove_confirm, domain))
                        .setPositiveButton(R.string.remove) { dialog, _ ->
                            prefs.removeTrustedDomain(domain)
                            Toast.makeText(
                                activity,
                                activity.getString(R.string.trusted_domain_removed, domain),
                                Toast.LENGTH_SHORT
                            ).show()
                            dialog.dismiss()
                            rebuildTop()
                        }
                        .setNegativeButton(R.string.cancel, null)
                        .show()
                }
            }
        }
    }

    private fun showDeveloperSettings() {
        showDetailSheet("Developer", accent = 0xFFFF6B4A.toInt()) { container ->
            val isMockEnabled = prefs.mockModeEnabled
            addToggleSetting(
                container,
                R.drawable.ic_settings,
                "Mock Data Mode",
                if (isMockEnabled) "Active — restart app to apply" else "Inactive — restart app to apply",
                isMockEnabled
            ) { enabled ->
                prefs.mockModeEnabled = enabled
                dev.xacnio.kciktv.shared.data.mock.MockConfig.enabled = enabled
                Toast.makeText(
                    activity,
                    if (enabled) "Mock mode ON — restart the app" else "Mock mode OFF — restart the app",
                    Toast.LENGTH_LONG
                ).show()
            }
        }
    }

    private fun showAddDomainDialog() {
        val inputLayout = android.widget.FrameLayout(activity).apply {
            setPadding(
                (24 * activity.resources.displayMetrics.density).toInt(),
                (16 * activity.resources.displayMetrics.density).toInt(),
                (24 * activity.resources.displayMetrics.density).toInt(),
                0
            )
        }
        val editText = android.widget.EditText(activity).apply {
            hint = activity.getString(R.string.trusted_domain_add_hint)
            inputType = android.text.InputType.TYPE_TEXT_VARIATION_URI
            setSingleLine(true)
        }
        inputLayout.addView(editText)

        AlertDialog.Builder(activity)
            .setTitle(R.string.trusted_domain_add_title)
            .setView(inputLayout)
            .setPositiveButton(R.string.add) { dialog, _ ->
                val domain = editText.text.toString().lowercase().trim()
                    .removePrefix("http://")
                    .removePrefix("https://")
                    .removePrefix("www.")
                    .trimEnd('/')

                if (domain.isBlank() || !domain.contains('.')) {
                    Toast.makeText(activity, R.string.trusted_domain_invalid, Toast.LENGTH_SHORT).show()
                    return@setPositiveButton
                }

                if (prefs.trustedDomains.contains(domain)) {
                    Toast.makeText(activity, R.string.trusted_domain_exists, Toast.LENGTH_SHORT).show()
                    return@setPositiveButton
                }

                prefs.addTrustedDomain(domain)
                Toast.makeText(
                    activity,
                    activity.getString(R.string.trusted_domain_added, domain),
                    Toast.LENGTH_SHORT
                ).show()
                dialog.dismiss()
                rebuildTop()
            }
            .setNegativeButton(R.string.cancel, null)
            .show()
    }
    
    private fun clearAppCache() {
        try {
            activity.cacheDir.deleteRecursively()

            // Clear emote and mention caches stored in filesDir
            activity.filesDir.listFiles()?.forEach { file ->
                if (file.name.startsWith("emotes_") || file.name.startsWith("mentions_")) {
                    file.delete()
                }
            }

            android.webkit.WebView(activity).apply {
                clearCache(true)
                destroy()
            }
            
            android.widget.Toast.makeText(
                activity,
                activity.getString(R.string.cache_cleared),
                android.widget.Toast.LENGTH_SHORT
            ).show()
        } catch (e: Exception) {
            android.util.Log.e("SettingsPanelManager", "Error clearing cache", e)
        }
    }
    
    private fun clearBlerpAuth() {
        try {
            val cookieManager = android.webkit.CookieManager.getInstance()
            cookieManager.removeAllCookies { success ->
                android.util.Log.d("SettingsPanelManager", "Cookies cleared: $success")
            }
            cookieManager.flush()
            
            activity.cachedBlerpFragment?.let {
                if (it.isAdded) it.dismissAllowingStateLoss()
            }
            activity.cachedBlerpFragment = null
            
            android.widget.Toast.makeText(
                activity,
                activity.getString(R.string.blerp_auth_cleared),
                android.widget.Toast.LENGTH_SHORT
            ).show()
        } catch (e: Exception) {
            android.util.Log.e("SettingsPanelManager", "Error clearing Blerp auth", e)
        }
    }
    
    /** The icon colour of the rows being built (the page's category colour; 0: plain white). */
    private var rowAccent: Int = 0

    private fun showDetailSheet(title: String, accent: Int = 0, setupContent: (LinearLayout) -> Unit) {
        pushPage(Page(title, { container ->
            rowAccent = accent
            setupContent(container)
            rowAccent = 0
        }))
    }

    /** The category's colour on a row's icon and its tile (as on the categories page). */
    private fun tintIcon(icon: android.widget.ImageView?) {
        val accent = rowAccent
        if (icon == null || accent == 0) return
        icon.backgroundTintList = android.content.res.ColorStateList.valueOf((accent and 0x00FFFFFF) or 0x2E000000)
        icon.imageTintList = android.content.res.ColorStateList.valueOf(accent)
    }
    
    /** A hairline between two rows of a settings card (aligned with the text, past the icon). */
    private fun separate(container: LinearLayout, insetDp: Int = 62) {
        val last = container.getChildAt(container.childCount - 1) ?: return
        if (last.tag != ROW_TAG) return
        val density = activity.resources.displayMetrics.density
        container.addView(View(activity).apply {
            layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 1).apply {
                marginStart = (insetDp * density).toInt()
            }
            setBackgroundResource(R.color.glass_hairline)
        })
    }
    
    private fun addSettingItem(
        container: LinearLayout,
        iconRes: Int?,
        title: String,
        subtitle: String?,
        emojiIcon: String? = null,
        onClick: () -> Unit
    ) {
        separate(container)
        val itemView = LayoutInflater.from(activity).inflate(R.layout.item_settings_row, container, false)
        itemView.tag = ROW_TAG
        
        val iconView = itemView.findViewById<android.widget.ImageView>(R.id.settingIcon)
        val emojiView = itemView.findViewById<TextView>(R.id.settingEmojiIcon)
        val titleView = itemView.findViewById<TextView>(R.id.settingTitle)
        val subtitleView = itemView.findViewById<TextView>(R.id.settingSubtitle)
        val chevron = itemView.findViewById<android.widget.ImageView>(R.id.settingChevron)
        
        if (emojiIcon != null) {
            iconView?.visibility = View.GONE
            emojiView?.visibility = View.VISIBLE
            emojiView?.text = emojiIcon
        } else if (iconRes != null) {
            iconView?.setImageResource(iconRes)
            iconView?.visibility = View.VISIBLE
            emojiView?.visibility = View.GONE
            tintIcon(iconView)
        } else {
            iconView?.visibility = View.GONE
            emojiView?.visibility = View.GONE
        }
        
        titleView?.text = title
        
        if (subtitle != null) {
            subtitleView?.text = subtitle
            subtitleView?.visibility = View.VISIBLE
        } else {
            subtitleView?.visibility = View.GONE
        }
        
        chevron?.visibility = View.VISIBLE
        
        itemView.setOnClickListener { onClick() }
        container.addView(itemView)
    }
    
    private fun addToggleSetting(
        container: LinearLayout,
        iconRes: Int,
        title: String,
        subtitle: String,
        initialState: Boolean,
        onToggle: (Boolean) -> Unit
    ) {
        separate(container)
        val itemView = LayoutInflater.from(activity).inflate(R.layout.item_settings_toggle, container, false)
        itemView.tag = ROW_TAG
        
        val iconView = itemView.findViewById<android.widget.ImageView>(R.id.settingIcon)
        val titleView = itemView.findViewById<TextView>(R.id.settingTitle)
        val subtitleView = itemView.findViewById<TextView>(R.id.settingSubtitle)
        val toggleBg = itemView.findViewById<FrameLayout>(R.id.toggleBackground)
        val toggleThumb = itemView.findViewById<View>(R.id.toggleThumb)
        
        iconView?.setImageResource(iconRes)
        tintIcon(iconView)
        titleView?.text = title
        subtitleView?.text = subtitle
        subtitleView?.visibility = if (subtitle.isBlank()) View.GONE else View.VISIBLE
        
        var isEnabled = initialState
        
        fun updateToggleState(animate: Boolean = true) {
            val endX = if (isEnabled) 24f * activity.resources.displayMetrics.density else 0f
            
            if (animate) {
                toggleThumb?.animate()?.translationX(endX)?.setDuration(150)?.start()
            } else {
                toggleThumb?.translationX = endX
            }
            
            if (isEnabled) {
                val onDrawable = android.graphics.drawable.GradientDrawable().apply {
                    shape = android.graphics.drawable.GradientDrawable.RECTANGLE
                    cornerRadius = 14 * activity.resources.displayMetrics.density
                    setColor(prefs.themeColor)
                }
                toggleBg?.background = onDrawable
            } else {
                toggleBg?.setBackgroundResource(R.drawable.bg_toggle_off)
            }
        }
        
        updateToggleState(false)
        
        itemView.setOnClickListener {
            isEnabled = !isEnabled
            updateToggleState()
            onToggle(isEnabled)
        }
        
        container.addView(itemView)
    }
    
    private fun getQualityLimitValue(): String {
        return when (prefs.mobileQualityLimit) {
            "none" -> activity.getString(R.string.quality_unlimited)
            "1080p" -> "1080p"
            "720p" -> "720p"
            "480p" -> "480p"
            "360p" -> "360p"
            else -> activity.getString(R.string.quality_unlimited)
        }
    }
    
    private fun getAppLanguageValue(): String {
        val savedLangRaw = prefs.languageRaw
        return when (savedLangRaw) {
            "system" -> activity.getString(R.string.system_default)
            else -> SupportedLanguages.getDisplayName(savedLangRaw)
        }
    }

    private fun getAppFontValue(): String {
        val fontId = prefs.appFont
        return FontManager.getOption(fontId)?.displayName
            ?: activity.getString(R.string.font_default)
    }
    
    private fun getVersionName(): String {
        return try {
            activity.packageManager.getPackageInfo(activity.packageName, 0).versionName ?: "?"
        } catch (_: Exception) { "?" }
    }
    
    private fun getChatAnimationValue(): String {
        return when (prefs.chatMessageAnimation) {
            "none" -> activity.getString(R.string.animation_none)
            "fade_in" -> activity.getString(R.string.animation_fade_in)
            "slide_left" -> activity.getString(R.string.animation_slide_left)
            "slide_right" -> activity.getString(R.string.animation_slide_right)
            "slide_bottom" -> activity.getString(R.string.animation_slide_bottom)
            "scale" -> activity.getString(R.string.animation_scale)
            "typewriter" -> activity.getString(R.string.animation_typewriter)
            "curtain" -> activity.getString(R.string.animation_curtain)
            "flip" -> activity.getString(R.string.animation_flip)
            else -> activity.getString(R.string.animation_none)
        }
    }
    
    private fun showQualityLimitDialog() {
        val qualities = arrayOf(activity.getString(R.string.quality_unlimited), "1080p", "720p", "480p", "360p")
        val qualityValues = arrayOf("none", "1080p", "720p", "480p", "360p")
        val currentIndex = qualityValues.indexOf(prefs.mobileQualityLimit).takeIf { it >= 0 } ?: 0
        
        pushChoicePage(activity.getString(R.string.setting_mobile_quality), qualities, currentIndex) { which ->
                prefs.mobileQualityLimit = qualityValues[which]
                activity.checkAndApplyQualityLimit()
        }
    }
    
    private fun showFontPickerSheet() {
        showDetailSheet(activity.getString(R.string.setting_app_font)) { container ->
            val density = activity.resources.displayMetrics.density

            fun addSectionHeader(title: String) {
                val header = TextView(activity).apply {
                    textSize = 11f
                    setTextColor(0xFF888888.toInt())
                    layoutParams = LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.MATCH_PARENT,
                        LinearLayout.LayoutParams.WRAP_CONTENT
                    ).apply {
                        topMargin = (12 * density).toInt()
                        bottomMargin = (4 * density).toInt()
                        marginStart = (20 * density).toInt()
                    }
                    text = title.uppercase()
                }
                container.addView(header)
            }

            fun addFontItem(opt: dev.xacnio.kciktv.shared.ui.font.FontOption) {
                val isGoogleFont = !opt.isSystem
                val itemView = LayoutInflater.from(activity)
                    .inflate(R.layout.item_font_option, container, false)
                val previewText  = itemView.findViewById<TextView>(R.id.fontPreview)
                val nameText     = itemView.findViewById<TextView>(R.id.fontName)
                val sourceText   = itemView.findViewById<TextView>(R.id.fontSource)
                val spinner      = itemView.findViewById<ProgressBar>(R.id.fontLoadingSpinner)
                val statusIcon   = itemView.findViewById<ImageView>(R.id.fontStatusIcon)
                val deleteButton = itemView.findViewById<ImageView>(R.id.fontDeleteButton)

                nameText.text = opt.displayName
                sourceText.text = if (isGoogleFont)
                    activity.getString(R.string.font_source_google)
                else
                    activity.getString(R.string.font_source_system)

                val fullTypeface: android.graphics.Typeface? = if (!isGoogleFont) {
                    FontManager.getSystemTypeface(opt.id)
                } else {
                    FontManager.getCachedGoogleFont(activity, opt.id)
                }
                var previewTypeface: android.graphics.Typeface? = fullTypeface
                    ?: if (isGoogleFont) FontManager.getCachedPreviewTypeface(activity, opt.id) else null

                fun applyPreview(tf: android.graphics.Typeface) {
                    previewText.typeface = tf
                    nameText.typeface = tf
                }
                previewTypeface?.let { applyPreview(it) }

                fun refreshStatus() {
                    val isSelected = opt.id == prefs.appFont
                    val isFullCached = isGoogleFont && FontManager.isGoogleFontCached(activity, opt.id)
                    when {
                        isSelected -> {
                            statusIcon.setImageResource(R.drawable.ic_check)
                            statusIcon.imageTintList = ColorStateList.valueOf(0xFF53FC18.toInt())
                            statusIcon.visibility = View.VISIBLE
                            deleteButton.visibility = View.GONE
                        }
                        isGoogleFont && isFullCached -> {
                            statusIcon.visibility = View.GONE
                            deleteButton.visibility = View.VISIBLE
                        }
                        isGoogleFont -> {
                            statusIcon.setImageResource(R.drawable.ic_download)
                            statusIcon.imageTintList = ColorStateList.valueOf(0xFF888888.toInt())
                            statusIcon.visibility = View.VISIBLE
                            deleteButton.visibility = View.GONE
                        }
                        else -> {
                            statusIcon.visibility = View.GONE
                            deleteButton.visibility = View.GONE
                        }
                    }
                }
                refreshStatus()

                // Auto-download subset preview if not yet cached
                if (isGoogleFont && previewTypeface == null) {
                    FontManager.downloadGoogleFontPreview(activity, opt.id) { tf ->
                        if (tf != null && previewTypeface == null) {
                            previewTypeface = tf
                            applyPreview(tf)
                        }
                    }
                }

                deleteButton.setOnClickListener {
                    if (opt.id == prefs.appFont) {
                        // Switch back to default before deleting
                        prefs.appFont = "default"
                        activity.currentAppTypeface = null
                        FontManager.applyToView(activity.binding.root, android.graphics.Typeface.DEFAULT)
                        activity.chatAdapter.setAppTypeface(null)
                    }
                    FontManager.deleteGoogleFont(activity, opt.id)
                    previewTypeface = null
                    previewText.typeface = android.graphics.Typeface.DEFAULT
                    nameText.typeface = android.graphics.Typeface.DEFAULT
                    refreshStatus()
                    FontManager.downloadGoogleFontPreview(activity, opt.id) { tf ->
                        if (tf != null) {
                            previewTypeface = tf
                            applyPreview(tf)
                        }
                    }
                }

                itemView.setOnClickListener {
                    when {
                        opt.id == prefs.appFont -> {
                            popPage()
                        }
                        fullTypeface != null -> {
                            prefs.appFont = opt.id
                            applyFontToActivity(fullTypeface)
                            popPage()
                        }
                        else -> {
                            statusIcon.visibility = View.GONE
                            deleteButton.visibility = View.GONE
                            spinner.visibility = View.VISIBLE
                            itemView.isClickable = false
                            FontManager.downloadGoogleFont(activity, opt.id) { typeface ->
                                spinner.visibility = View.GONE
                                itemView.isClickable = true
                                if (typeface != null) {
                                    applyPreview(typeface)
                                    prefs.appFont = opt.id
                                    applyFontToActivity(typeface)
                                    popPage()
                                } else {
                                    refreshStatus()
                                    Toast.makeText(activity, R.string.font_download_failed, Toast.LENGTH_SHORT).show()
                                }
                            }
                        }
                    }
                }

                container.addView(itemView)
            }

            addSectionHeader(activity.getString(R.string.font_section_system))
            FontManager.systemFonts.forEach { addFontItem(it) }

            val googleByCategory = FontManager.googleFonts.groupBy { it.category }
            val categoryLabels = mapOf(
                "sans"    to activity.getString(R.string.font_category_sans),
                "serif"   to activity.getString(R.string.font_category_serif),
                "display" to activity.getString(R.string.font_category_display),
                "mono"    to activity.getString(R.string.font_category_mono)
            )
            listOf("sans", "serif", "display", "mono").forEach { cat ->
                googleByCategory[cat]?.let { fonts ->
                    addSectionHeader(categoryLabels[cat] ?: cat)
                    fonts.forEach { addFontItem(it) }
                }
            }
        }
    }

    private fun applyFontToActivity(typeface: android.graphics.Typeface) {
        // Update factory reference so all future inflations use the new font
        activity.currentAppTypeface = typeface
        FontManager.applyToView(activity.binding.root, typeface)
        // Recycled ViewHolders keep the old font otherwise
        activity.chatAdapter.setAppTypeface(typeface)
    }

    private fun showAppLanguageDialog() {
        val languages = SupportedLanguages.getDisplayNamesForDialog(
            activity, 
            activity.getString(R.string.system_default)
        )
        val locales = SupportedLanguages.getCodesForDialog()
        val currentIndex = SupportedLanguages.getDialogIndex(prefs.languageRaw)
        
        pushChoicePage(activity.getString(R.string.setting_app_language), languages, currentIndex) { which ->
                val selectedLocale = locales[which]
                
                prefs.language = selectedLocale
                
                val locale = if (selectedLocale == "system") {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
                        android.content.res.Resources.getSystem().configuration.locales.get(0)
                    } else {
                        @Suppress("DEPRECATION")
                        android.content.res.Resources.getSystem().configuration.locale
                    }
                } else {
                    java.util.Locale(selectedLocale)
                }
                
                java.util.Locale.setDefault(locale)
                val config = activity.resources.configuration
                config.setLocale(locale)
                @Suppress("DEPRECATION")
                activity.resources.updateConfiguration(config, activity.resources.displayMetrics)
                
                hideSettingsPanel()
                
                activity.recreate()
        }
    }
    
    private fun showUpdateChannelDialog() {
        val options = arrayOf(
            activity.getString(R.string.stable),
            activity.getString(R.string.beta)
        )
        val values = arrayOf("stable", "beta")
        val currentIndex = values.indexOf(prefs.updateChannel).takeIf { it >= 0 } ?: 0

        pushChoicePage(activity.getString(R.string.setting_update_channel), options, currentIndex) { which ->
                prefs.updateChannel = values[which]
        }
    }
    
    private fun showChatAnimationDialog() {
        val options = arrayOf(
            activity.getString(R.string.animation_none),
            activity.getString(R.string.animation_fade_in),
            activity.getString(R.string.animation_slide_left),
            activity.getString(R.string.animation_slide_right),
            activity.getString(R.string.animation_slide_bottom),
            activity.getString(R.string.animation_scale),
            activity.getString(R.string.animation_typewriter),
            activity.getString(R.string.animation_curtain),
            activity.getString(R.string.animation_flip)
        )
        val values = arrayOf("none", "fade_in", "slide_left", "slide_right", "slide_bottom", "scale", "typewriter", "curtain", "flip")
        val currentIndex = values.indexOf(prefs.chatMessageAnimation).takeIf { it >= 0 } ?: 0

        pushChoicePage(activity.getString(R.string.setting_chat_animation), options, currentIndex) { which ->
                prefs.chatMessageAnimation = values[which]
                try {
                    activity.chatUiManager.updateChatMessageAnimation()
                } catch (_: Exception) { }
        }
    }
    
    internal fun checkForUpdates(isSilent: Boolean = false) {
        if (!isSilent) {
            Toast.makeText(activity, R.string.checking_updates, Toast.LENGTH_SHORT).show()
        }
        
        activity.lifecycleScope.launch {
            try {
                updateRepository.getLatestRelease(prefs.updateChannel).onSuccess { release ->
                    activity.runOnUiThread {
                        if (release != null) {
                            val currentVersion = BuildConfig.VERSION_NAME
                            val newVersion = release.tagName.replace("v", "")
                            
                            if (newVersion != currentVersion) {
                                showModernUpdateDialog(release, currentVersion, newVersion)
                            } else if (!isSilent) {
                                Toast.makeText(activity, R.string.no_updates, Toast.LENGTH_SHORT).show()
                            }
                        } else if (!isSilent) {
                            Toast.makeText(activity, R.string.no_updates, Toast.LENGTH_SHORT).show()
                        }
                    }
                }.onFailure {
                    activity.runOnUiThread {
                        if (!isSilent) {
                            Toast.makeText(activity, R.string.update_check_failed, Toast.LENGTH_SHORT).show()
                        }
                    }
                }
            } catch (e: Exception) {
                activity.runOnUiThread {
                    if (!isSilent) {
                        Toast.makeText(activity, R.string.update_check_failed, Toast.LENGTH_SHORT).show()
                    }
                }
            }
        }
    }
    
    private fun showModernUpdateDialog(release: dev.xacnio.kciktv.shared.data.model.GithubRelease, currentVersion: String, newVersion: String) {
        val dialogView = LayoutInflater.from(activity).inflate(R.layout.dialog_update, null)
        
        val dialog = AlertDialog.Builder(activity, R.style.TransparentAlertDialog)
            .setView(dialogView)
            .setCancelable(true)
            .create()
        
        val titleView = dialogView.findViewById<TextView>(R.id.updateTitle)
        val versionView = dialogView.findViewById<TextView>(R.id.updateVersion)
        val changelogView = dialogView.findViewById<TextView>(R.id.updateChangelog)
        val btnLater = dialogView.findViewById<com.google.android.material.button.MaterialButton>(R.id.btnUpdateLater)
        val btnUpdateNow = dialogView.findViewById<com.google.android.material.button.MaterialButton>(R.id.btnUpdateNow)
        val progressSection = dialogView.findViewById<LinearLayout>(R.id.progressSection)
        val progressBar = dialogView.findViewById<ProgressBar>(R.id.updateProgressBar)
        val progressPercent = dialogView.findViewById<TextView>(R.id.progressPercent)
        val downloadSize = dialogView.findViewById<TextView>(R.id.downloadSize)
        val downloadSpeed = dialogView.findViewById<TextView>(R.id.downloadSpeed)
        
        titleView.text = activity.getString(R.string.update_available_title)
        versionView.text = activity.getString(R.string.update_version_format, currentVersion, newVersion)
        
        val changelog = release.body.trim()
        if (changelog.isNotEmpty()) {
            val formattedChangelog = changelog
                .replace(Regex("^#+\\s*(.+)$", RegexOption.MULTILINE), "$1")  // Remove markdown headers
                .replace(Regex("^[-*]\\s*", RegexOption.MULTILINE), "• ")     // Convert bullets
                .replace(Regex("\\*\\*(.+?)\\*\\*"), "$1")                     // Remove bold
                .replace(Regex("\\*(.+?)\\*"), "$1")                           // Remove italic
                .trim()
            changelogView.text = formattedChangelog
        } else {
            changelogView.text = activity.getString(R.string.update_available_msg, newVersion)
        }
        dev.xacnio.kciktv.mobile.util.DialogUtils.setupClickableLinks(changelogView)
        
        btnLater.setOnClickListener {
            dialog.dismiss()
        }
        
        var isDownloading = false
        
        btnUpdateNow.setOnClickListener {
            if (isDownloading) return@setOnClickListener
            isDownloading = true
            btnUpdateNow.isEnabled = false
            btnLater.isEnabled = false
            btnUpdateNow.alpha = 0.5f
            btnLater.alpha = 0.5f
            
            progressSection.visibility = View.VISIBLE
            progressBar.progress = 0
            progressPercent.text = "0%"
            downloadSize.text = ""
            downloadSpeed.text = ""
            
            val asset = release.assets.firstOrNull { it.name.endsWith(".apk") }
            if (asset != null) {
                downloadAndInstallApk(asset.downloadUrl, asset.size) { progress, downloadedBytes, totalBytes, speed ->
                    activity.runOnUiThread {
                        if (progress >= 0) {
                            progressBar.progress = progress
                            progressPercent.text = "$progress%"
                            downloadSize.text = "${formatFileSize(downloadedBytes)} / ${formatFileSize(totalBytes)}"
                            if (speed > 0) {
                                downloadSpeed.text = "${formatFileSize(speed.toLong())}/s"
                            }
                        } else {
                            if (progress == -1) {
                                dialog.dismiss()
                            }
                        }
                    }
                }
            } else {
                Toast.makeText(activity, activity.getString(R.string.apk_not_found), Toast.LENGTH_SHORT).show()
                dialog.dismiss()
            }
        }
        
        dialog.window?.setBackgroundDrawableResource(android.R.color.transparent)
        dialog.show()
    }
    
    private fun downloadAndInstallApk(
        url: String, 
        totalSize: Long,
        onProgress: (progress: Int, downloadedBytes: Long, totalBytes: Long, speed: Float) -> Unit
    ) {
        activity.lifecycleScope.launch(Dispatchers.IO) {
            try {
                val client = OkHttpClient()
                val request = Request.Builder().url(url).build()
                val response = client.newCall(request).execute()
                
                if (response.isSuccessful && response.body != null) {
                    val body = response.body!!
                    val contentLength = if (body.contentLength() > 0) body.contentLength() else totalSize
                    val inputStream = body.byteStream()
                    val apkFile = File(File(activity.cacheDir, "update").apply { mkdirs() }, "update.apk")
                    val outputStream = FileOutputStream(apkFile)
                    
                    val buffer = ByteArray(8 * 1024)
                    var bytesRead: Int
                    var totalBytesRead: Long = 0
                    var lastProgressTime = System.currentTimeMillis()
                    var lastBytesRead: Long = 0
                    var currentSpeed: Float = 0f
                    
                    while (inputStream.read(buffer).also { bytesRead = it } != -1) {
                        outputStream.write(buffer, 0, bytesRead)
                        totalBytesRead += bytesRead
                        
                        val currentTime = System.currentTimeMillis()
                        val elapsedTime = currentTime - lastProgressTime
                        
                        if (elapsedTime >= 500) {
                            val bytesInInterval = totalBytesRead - lastBytesRead
                            currentSpeed = (bytesInInterval * 1000f) / elapsedTime
                            lastProgressTime = currentTime
                            lastBytesRead = totalBytesRead
                        }
                        
                        if (contentLength > 0) {
                            val progress = (totalBytesRead * 100 / contentLength).toInt()
                            onProgress(progress, totalBytesRead, contentLength, currentSpeed)
                        }
                    }
                    
                    outputStream.flush()
                    outputStream.close()
                    inputStream.close()
                    
                    withContext(Dispatchers.Main) {
                        onProgress(100, totalBytesRead, contentLength, currentSpeed)
                        installApk(apkFile)
                    }
                } else {
                    withContext(Dispatchers.Main) {
                        Toast.makeText(activity, R.string.download_failed, Toast.LENGTH_SHORT).show()
                        onProgress(-1, 0, 0, 0f)
                    }
                }
            } catch (e: Exception) {
                withContext(Dispatchers.Main) {
                    Toast.makeText(activity, activity.getString(R.string.download_failed) + ": ${e.message}", Toast.LENGTH_SHORT).show()
                    onProgress(-1, 0, 0, 0f)
                }
            }
        }
    }
    
    private fun installApk(file: File) {
        val uri = FileProvider.getUriForFile(activity, "${activity.packageName}.fileprovider", file)
        val intent = Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(uri, "application/vnd.android.package-archive")
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        activity.startActivity(intent)
    }
    
    private fun formatFileSize(bytes: Long): String {
        return when {
            bytes < 1024 -> "$bytes B"
            bytes < 1024 * 1024 -> String.format("%.1f KB", bytes / 1024f)
            bytes < 1024 * 1024 * 1024 -> String.format("%.1f MB", bytes / (1024f * 1024f))
            else -> String.format("%.2f GB", bytes / (1024f * 1024f * 1024f))
        }
    }

    private companion object {
        const val ROW_TAG = "settings_row"
    }
}
