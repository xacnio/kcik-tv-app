package dev.xacnio.kciktv.mobile.ui.player

import android.content.pm.ActivityInfo
import android.graphics.Color
import android.transition.AutoTransition
import android.transition.TransitionManager
import android.util.Log
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.view.animation.AccelerateDecelerateInterpolator
import android.widget.Toast
import androidx.constraintlayout.widget.ConstraintLayout
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.mobile.ui.feed.StreamFeedAdapter
import dev.xacnio.kciktv.shared.data.model.PinnedMessage

class FullscreenToggleManager(private val activity: MobilePlayerActivity) {

    private val binding get() = activity.binding
    private val vodManager get() = activity.vodManager
    private val fullscreenManager get() = activity.fullscreenManager
    private val prefs get() = activity.prefs
    private val chatUiManager get() = activity.chatUiManager

    // Theatre mode: portrait fullscreen with a transparent chat overlay.
    var isTheatreMode = false
        private set

    var hasAutoEnteredTheatreMode = false

    // Saved state for PiP transition
    private var savedVideoParams: ConstraintLayout.LayoutParams? = null
    private var savedResizeMode: com.amazonaws.ivs.player.ResizeMode? = null

    private var originalOverlayParent: android.view.ViewGroup? = null
    private var originalOverlayIndex: Int = -1
    private var originalOverlayParams: android.view.ViewGroup.LayoutParams? = null
    
    private var originalInfoPanelParent: android.view.ViewGroup? = null
    private var originalInfoPanelIndex: Int = -1
    private var originalInfoPanelParams: android.view.ViewGroup.LayoutParams? = null

    private var originalActionBarParent: android.view.ViewGroup? = null
    private var originalActionBarIndex: Int = -1
    private var originalActionBarParams: android.view.ViewGroup.LayoutParams? = null

    private var originalPinnedParent: android.view.ViewGroup? = null
    private var originalPinnedIndex: Int = -1
    private var originalPinnedParams: android.view.ViewGroup.LayoutParams? = null

    private var originalPollParent: android.view.ViewGroup? = null
    private var originalPollIndex: Int = -1
    private var originalPollParams: android.view.ViewGroup.LayoutParams? = null

    private var originalPredictionParent: android.view.ViewGroup? = null
    private var originalPredictionIndex: Int = -1
    private var originalPredictionParams: android.view.ViewGroup.LayoutParams? = null

    private var theatreTopBar: android.widget.LinearLayout? = null
    
    private var originalViewerParent: android.view.ViewGroup? = null
    private var originalViewerIndex: Int = -1
    private var originalViewerParams: android.view.ViewGroup.LayoutParams? = null

    private var originalClipParent: android.view.ViewGroup? = null
    private var originalClipIndex: Int = -1
    private var originalClipParams: android.view.ViewGroup.LayoutParams? = null

    private var originalMuteParent: android.view.ViewGroup? = null
    private var originalMuteIndex: Int = -1
    private var originalMuteParams: android.view.ViewGroup.LayoutParams? = null

    private var originalDividerParent: android.view.ViewGroup? = null
    private var originalDividerIndex: Int = -1
    private var originalDividerParams: android.view.ViewGroup.LayoutParams? = null

    private var originalTimeParent: android.view.ViewGroup? = null
    private var originalTimeIndex: Int = -1
    private var originalTimeParams: android.view.ViewGroup.LayoutParams? = null

    private var originalFullscreenParent: android.view.ViewGroup? = null
    private var originalFullscreenIndex: Int = -1
    private var originalFullscreenParams: android.view.ViewGroup.LayoutParams? = null

    private var originalQualityParent: android.view.ViewGroup? = null
    private var originalQualityIndex: Int = -1
    private var originalQualityParams: android.view.ViewGroup.LayoutParams? = null

    private var originalSettingsParent: android.view.ViewGroup? = null
    private var originalSettingsIndex: Int = -1
    private var originalSettingsParams: android.view.ViewGroup.LayoutParams? = null

    private var originalReturnLiveParent: android.view.ViewGroup? = null
    private var originalReturnLiveIndex: Int = -1
    private var originalReturnLiveParams: android.view.ViewGroup.LayoutParams? = null

    private var originalEmoteComboParent: android.view.ViewGroup? = null
    private var originalEmoteComboIndex: Int = -1
    private var originalEmoteComboParams: android.view.ViewGroup.LayoutParams? = null

    private var originalFloatingEmoteParent: android.view.ViewGroup? = null
    private var originalFloatingEmoteIndex: Int = -1
    private var originalFloatingEmoteParams: android.view.ViewGroup.LayoutParams? = null

    private var originalPinnedGiftsParent: android.view.ViewGroup? = null
    private var originalPinnedGiftsIndex: Int = -1
    private var originalPinnedGiftsParams: android.view.ViewGroup.LayoutParams? = null

    var isSideChatVisible = false
        private set
    private var originalChatParent: android.view.ViewGroup? = null
    private var originalChatIndex: Int = -1
    private var originalChatParams: android.view.ViewGroup.LayoutParams? = null

    // Tablet split view: ActionBar moved to the side panel.
    private var isActionBarReparentedToSide = false

    private var originalVideoDimensionRatio: String? = null
    private var isTheatreFitMode = false
    private var originalResizeMode: com.amazonaws.ivs.player.ResizeMode? = null
    
    private var currentVideoWidth: Int = 0
    private var currentVideoHeight: Int = 0

    fun updateVideoSize(width: Int, height: Int) {
        currentVideoWidth = width
        currentVideoHeight = height
        
        if (isTheatreMode) {
             val params = binding.videoContainer.layoutParams as ConstraintLayout.LayoutParams
             
             if (isTheatreFitMode) {
                 // FIT Mode: Always enforce 16:9 regardless of actual video size
                 params.dimensionRatio = "16:9"
             } else {
                 // ZOOM Mode: Use native video aspect ratio
                 if (width > 0 && height > 0) {
                     params.dimensionRatio = "$width:$height"
                 }
             }
             binding.videoContainer.layoutParams = params
        }
    }

    fun toggleTheatreFitMode() {
        if (!isTheatreMode) return

        isTheatreFitMode = !isTheatreFitMode
        
        val metrics = activity.resources.displayMetrics
        val sHeight = metrics.heightPixels
        
        val params = binding.videoContainer.layoutParams as ConstraintLayout.LayoutParams
        if (isTheatreFitMode) {
            // FIT: keep the video inside the stage (top 15% to ~35% above the bottom) so any aspect ratio clears the chat.
            params.width = ConstraintLayout.LayoutParams.MATCH_CONSTRAINT
            params.height = ConstraintLayout.LayoutParams.MATCH_CONSTRAINT
            
            val targetRatio = if (currentVideoWidth > 0 && currentVideoHeight > 0 && !isTheatreFitMode) {
                "$currentVideoWidth:$currentVideoHeight"
            } else {
                originalVideoDimensionRatio ?: "16:9"
            }
            params.dimensionRatio = targetRatio
            
            params.matchConstraintPercentHeight = 1.0f 
            params.matchConstraintPercentWidth = 1.0f
            
            params.topMargin = (sHeight * 0.15f).toInt()
            params.bottomMargin = (sHeight * 0.35f).toInt()
            
            params.topToTop = ConstraintLayout.LayoutParams.PARENT_ID
            params.bottomToBottom = ConstraintLayout.LayoutParams.PARENT_ID
            params.startToStart = ConstraintLayout.LayoutParams.PARENT_ID
            params.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
            
            params.verticalBias = 0.5f
            
            theatreModeChatCollapsedHeight = (sHeight * 0.45f).toInt()
            theatreModeChatExpandedHeight = (sHeight * 0.70f).toInt()
            
            binding.videoContainer.scaleX = 1f
            binding.videoContainer.scaleY = 1f
        } else {
            // ZOOM: Height 100%, Width overflows (Center Crop effect)
            val ratioVal = if (currentVideoWidth > 0 && currentVideoHeight > 0) {
                 currentVideoWidth.toFloat() / currentVideoHeight.toFloat()
            } else {
                 16f / 9f
            }
            val zWidth = (sHeight * ratioVal).toInt()
            
            params.dimensionRatio = null
            params.width = zWidth
            params.height = sHeight
            params.matchConstraintPercentHeight = 1.0f
            params.matchConstraintPercentWidth = 1.0f
            
            params.topMargin = 0
            params.bottomMargin = 0
            params.topToTop = ConstraintLayout.LayoutParams.PARENT_ID
            params.bottomToBottom = ConstraintLayout.LayoutParams.PARENT_ID
            params.startToStart = ConstraintLayout.LayoutParams.PARENT_ID
            params.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
            
            params.verticalBias = 0.5f 
            
            theatreModeChatCollapsedHeight = (sHeight * 0.30f).toInt()
            theatreModeChatExpandedHeight = (sHeight * 0.55f).toInt()
        }
        binding.videoContainer.layoutParams = params
        
        val chatParams = binding.chatContainer.layoutParams as ConstraintLayout.LayoutParams
        chatParams.height = theatreModeChatCollapsedHeight
        binding.chatContainer.layoutParams = chatParams
    }

    /** [forceReset] skips the already-clean check (used by playChannel). */
    internal fun cleanupSideChat(forceReset: Boolean = false) {
        if (!forceReset && !isSideChatVisible && binding.sideChatContainer.visibility != View.VISIBLE) return
        
        val chat = binding.chatContainer
        binding.sideChatContainer.visibility = View.GONE
        
        if (chat.parent == binding.sideChatContainer) {
            binding.sideChatContainer.removeView(chat)
            chat.setOnTouchListener(null)
            
            if (originalChatParent != null) {
                val safeIndex = if (originalChatIndex in 0..originalChatParent!!.childCount) originalChatIndex else -1
                originalChatParent?.addView(chat, safeIndex, originalChatParams)
            }
        }
        
        if (isActionBarReparentedToSide) {
            val actionBar = binding.actionBar
            if (actionBar.parent == binding.sideChatContainer) {
                binding.sideChatContainer.removeView(actionBar)
                
                if (originalActionBarParent != null) {
                    val safeIndex = if (originalActionBarIndex in 0..originalActionBarParent!!.childCount) originalActionBarIndex else -1
                    originalActionBarParent?.addView(actionBar, safeIndex, originalActionBarParams)
                }
                isActionBarReparentedToSide = false
                originalActionBarParent = null
            }
        }

        chat.setBackgroundColor(android.graphics.Color.parseColor("#0f0f0f"))
        isSideChatVisible = false
        originalChatParent = null 
        
        // Always reset the video params, or the split-screen layout can stick.
        val params = binding.videoContainer.layoutParams as ConstraintLayout.LayoutParams
        params.endToStart = ConstraintLayout.LayoutParams.UNSET
        params.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
        binding.videoContainer.layoutParams = params

        activity.chatRulesManager.updateContainer(activity.binding.bottomSheetCoordinator)
    }

    fun toggleFullscreen() {
        if (activity.isFullscreen) {
            exitFullscreen()
        } else {
            enterFullscreen()
        }
    }

    fun onChatJumpToBottomClicked() {
        if (isTheatreMode) {
             collapseTheatreModeChat()
        }
    }

    /** Portrait fullscreen: video covers the screen, chat overlays the bottom with a gradient fade. */
    fun enterTheatreMode() {
        if (isTheatreMode) {
            exitTheatreMode()
            return
        }

        // Clean up tablet side chat first, or reparenting throws ClassCastException.
        if (isSideChatVisible) {
            cleanupSideChat()
        }

        isTheatreMode = true

        // Update PiP state immediately to disable auto-PiP
        activity.updatePiPUi()

        // Keep portrait for theatre mode (it's a portrait-specific feature)
        activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_PORTRAIT

        // Hide status bar but keep navigation bar visible
        val windowInsetsController = WindowInsetsControllerCompat(activity.window, activity.window.decorView)
        windowInsetsController.hide(WindowInsetsCompat.Type.statusBars())
        windowInsetsController.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        
        // Update nav bar color (handled by Activity logic: Theatre -> Transparent, Standard -> #0f0f0f)
        activity.updateNavigationBarColor(true)

        // Same approach as StreamFeedAdapter.setScaleMode.
        val displayMetrics = activity.resources.displayMetrics
        val screenHeight = displayMetrics.heightPixels
        (screenHeight * (16f / 9f)).toInt()

        // Fit mode default: chat takes the bottom 45% (expands on scroll).
        theatreModeChatCollapsedHeight = (screenHeight * 0.45f).toInt()
        theatreModeChatExpandedHeight = (screenHeight * 0.70f).toInt()
        
        val chatParams = binding.chatContainer.layoutParams as ConstraintLayout.LayoutParams
        chatParams.topToTop = ConstraintLayout.LayoutParams.UNSET
        chatParams.topToBottom = ConstraintLayout.LayoutParams.UNSET
        chatParams.bottomToBottom = ConstraintLayout.LayoutParams.PARENT_ID
        chatParams.startToStart = ConstraintLayout.LayoutParams.PARENT_ID
        chatParams.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
        chatParams.width = 0
        chatParams.height = theatreModeChatCollapsedHeight
        chatParams.matchConstraintPercentHeight = 1f
        // No bottom margin - content extends to edge, nav bar overlays
        chatParams.bottomMargin = 0
        binding.chatContainer.layoutParams = chatParams
        
        binding.playerSeekBar.visibility = View.GONE
        
        // Chat has a fixed height here: lift it above the keyboard with bottomMargin (padding would shrink it).
        androidx.core.view.ViewCompat.setOnApplyWindowInsetsListener(binding.chatContainer) { view, insets ->
            val imeInsets = insets.getInsets(androidx.core.view.WindowInsetsCompat.Type.ime())
            val systemBars = insets.getInsets(androidx.core.view.WindowInsetsCompat.Type.systemBars())
            
            val navHeight = systemBars.bottom
            val keyboardHeight = imeInsets.bottom
            
            val params = view.layoutParams as ConstraintLayout.LayoutParams
            // Keyboard height minus nav bar height, so there's no gap.
            params.bottomMargin = if (keyboardHeight > 0) {
                 kotlin.math.max(0, keyboardHeight - navHeight)
            } else {
                 0 
            }
            
            view.layoutParams = params
            
            // Zero vertical padding so it doesn't double up with the margin.
            view.setPadding(view.paddingLeft, 0, view.paddingRight, 0)
            view.post { activity.chatUiManager.updateComposeMode() }
            
            // 60% black behind chat while the keyboard is open, for readability.
            if (keyboardHeight > 0) {
                binding.chatListContainer.setBackgroundColor(android.graphics.Color.parseColor("#99000000"))
                binding.quickEmoteRecyclerView.setBackgroundColor(android.graphics.Color.parseColor("#99000000"))
            } else {
                binding.chatListContainer.setBackgroundColor(android.graphics.Color.TRANSPARENT)
                binding.quickEmoteRecyclerView.setBackgroundColor(android.graphics.Color.TRANSPARENT)
            }
            
            insets
        }

        binding.chatContainer.visibility = View.VISIBLE
        binding.chatContainer.setBackgroundColor(Color.TRANSPARENT)
        ViewCompat.setElevation(binding.chatContainer, 1000f)
        ViewCompat.setTranslationZ(binding.chatContainer, 1000f)
        binding.chatContainer.outlineProvider = null
        
        // Disable clipping so translated views are visible above keyboard
        binding.chatContainer.clipChildren = false
        binding.chatContainer.clipToPadding = false
        binding.root.clipChildren = false
        binding.playerScreenContainer.clipChildren = false

        binding.chatListContainer.setBackgroundColor(android.graphics.Color.TRANSPARENT)
        binding.chatInputRoot.setBackgroundColor(android.graphics.Color.TRANSPARENT)
        activity.chatDock.setOverlayMode(true)
        binding.chatInput.setBackgroundResource(dev.xacnio.kciktv.R.drawable.bg_chat_input_border)
        
        ViewCompat.setElevation(binding.chatInputRoot, 2000f)
        ViewCompat.setTranslationZ(binding.chatInputRoot, 2000f)
        
        binding.quickEmoteRecyclerView.setBackgroundColor(android.graphics.Color.TRANSPARENT)
        ViewCompat.setElevation(binding.quickEmoteRecyclerView, 2000f)
        ViewCompat.setTranslationZ(binding.quickEmoteRecyclerView, 2000f)
        
        binding.chatContainer.bringToFront()
        binding.playerScreenContainer.invalidate()

        binding.theatreBottomGradient.let { gradient ->
            gradient.visibility = View.VISIBLE
            val gradientParams = gradient.layoutParams as? ConstraintLayout.LayoutParams
            gradientParams?.let {
                it.height = (screenHeight * 0.50f).toInt()
                gradient.layoutParams = it
            }
            ViewCompat.setElevation(gradient, 1f)
            ViewCompat.setZ(gradient, 1f)
        }

        // The video overlay stays in its own hierarchy, below the chat's elevation, so chat remains on top.
        binding.videoOverlay.setBackgroundResource(R.drawable.gradient_bottom_dark)
        
        // Below the chat's 1000f/2000f elevation.
        ViewCompat.setElevation(binding.videoOverlay, 100f)
        ViewCompat.setZ(binding.videoOverlay, 100f)
        binding.videoOverlay.isClickable = true

        binding.mobileHeader.visibility = View.GONE
        binding.infoPanel.visibility = View.GONE
        binding.actionBar.visibility = View.GONE

        // Theatre top bar (always visible).
        if (theatreTopBar == null) {
            theatreTopBar = android.widget.LinearLayout(activity).apply {
                id = View.generateViewId()
                orientation = android.widget.LinearLayout.HORIZONTAL
                layoutParams = ConstraintLayout.LayoutParams(ConstraintLayout.LayoutParams.MATCH_PARENT, ConstraintLayout.LayoutParams.WRAP_CONTENT).apply {
                    topToTop = ConstraintLayout.LayoutParams.PARENT_ID
                    startToStart = ConstraintLayout.LayoutParams.PARENT_ID
                    endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
                }
                setPadding(
                    (16 * activity.resources.displayMetrics.density).toInt(),
                    (8 * activity.resources.displayMetrics.density).toInt(),
                    (16 * activity.resources.displayMetrics.density).toInt(),
                    (8 * activity.resources.displayMetrics.density).toInt()
                )
                background = android.graphics.drawable.GradientDrawable(
                    android.graphics.drawable.GradientDrawable.Orientation.TOP_BOTTOM,
                    intArrayOf(android.graphics.Color.parseColor("#D9000000"), android.graphics.Color.TRANSPARENT)
                ) 
                gravity = android.view.Gravity.CENTER_VERTICAL
                isClickable = true 
            }
            (binding.root as android.view.ViewGroup).addView(theatreTopBar)
            ViewCompat.setElevation(theatreTopBar!!, 160f)
            ViewCompat.setZ(theatreTopBar!!, 160f)

            val returnLiveBtn = binding.returnToLiveButton
            originalReturnLiveParent = returnLiveBtn.parent as android.view.ViewGroup
            originalReturnLiveIndex = originalReturnLiveParent?.indexOfChild(returnLiveBtn) ?: -1
            originalReturnLiveParams = returnLiveBtn.layoutParams
            
            originalReturnLiveParent?.removeView(returnLiveBtn)
            
             val returnLiveParams = android.widget.LinearLayout.LayoutParams(
                 android.widget.LinearLayout.LayoutParams.WRAP_CONTENT, 
                 (28 * activity.resources.displayMetrics.density).toInt()
             ).apply {
                 marginEnd = (8 * activity.resources.displayMetrics.density).toInt()
                 gravity = android.view.Gravity.CENTER_VERTICAL
             }
             returnLiveBtn.layoutParams = returnLiveParams
             theatreTopBar?.addView(returnLiveBtn)
            
            val viewerLayout = binding.viewerLayout
            originalViewerParent = viewerLayout.parent as android.view.ViewGroup
            originalViewerIndex = originalViewerParent?.indexOfChild(viewerLayout) ?: -1
            originalViewerParams = viewerLayout.layoutParams
            originalViewerParent?.removeView(viewerLayout)
            theatreTopBar?.addView(viewerLayout)

            val uptimeDivider = binding.uptimeDivider
            if (uptimeDivider.visibility == View.VISIBLE || activity.prefs.isLoggedIn) {
                 originalDividerParent = uptimeDivider.parent as android.view.ViewGroup
                 originalDividerIndex = originalDividerParent?.indexOfChild(uptimeDivider) ?: -1
                 originalDividerParams = uptimeDivider.layoutParams
                 
                 originalDividerParent?.removeView(uptimeDivider)
                 
                 uptimeDivider.visibility = View.VISIBLE
                 theatreTopBar?.addView(uptimeDivider)
            }

            val timeBadge = binding.streamTimeBadge
            if (timeBadge.visibility == View.VISIBLE || activity.prefs.isLoggedIn) {
                 // Only move if it's potentially visible or enabled
                 originalTimeParent = timeBadge.parent as android.view.ViewGroup
                 originalTimeIndex = originalTimeParent?.indexOfChild(timeBadge) ?: -1
                 originalTimeParams = timeBadge.layoutParams
                 
                 originalTimeParent?.removeView(timeBadge)
                 
                 val timeParams = android.widget.LinearLayout.LayoutParams(android.widget.LinearLayout.LayoutParams.WRAP_CONTENT, android.widget.LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                     marginStart = (8 * activity.resources.displayMetrics.density).toInt()
                     gravity = android.view.Gravity.CENTER_VERTICAL
                 }
                 timeBadge.layoutParams = timeParams
                 timeBadge.visibility = View.VISIBLE
                 theatreTopBar?.addView(timeBadge)
            }

            theatreTopBar?.addView(android.view.View(activity).apply {
                 layoutParams = android.widget.LinearLayout.LayoutParams(0, 1, 1f)
            })

            val qualityBadge = binding.videoQualityBadge
            originalQualityParent = qualityBadge.parent as android.view.ViewGroup
            originalQualityIndex = originalQualityParent?.indexOfChild(qualityBadge) ?: -1
            originalQualityParams = qualityBadge.layoutParams
            originalQualityParent?.removeView(qualityBadge)
            
            val qualityParams = android.widget.LinearLayout.LayoutParams(android.widget.LinearLayout.LayoutParams.WRAP_CONTENT, android.widget.LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                 marginStart = (12 * activity.resources.displayMetrics.density).toInt()
                 gravity = android.view.Gravity.CENTER_VERTICAL
            }
            qualityBadge.layoutParams = qualityParams
            theatreTopBar?.addView(qualityBadge)

            val settingsBtn = binding.videoSettingsButton
            originalSettingsParent = settingsBtn.parent as android.view.ViewGroup
            originalSettingsIndex = originalSettingsParent?.indexOfChild(settingsBtn) ?: -1
            originalSettingsParams = settingsBtn.layoutParams
            originalSettingsParent?.removeView(settingsBtn)
            
            val settingsParams = android.widget.LinearLayout.LayoutParams((36 * activity.resources.displayMetrics.density).toInt(), (36 * activity.resources.displayMetrics.density).toInt()).apply {
                 marginStart = (8 * activity.resources.displayMetrics.density).toInt()
                 gravity = android.view.Gravity.CENTER_VERTICAL
            }
            settingsBtn.layoutParams = settingsParams
            settingsBtn.setPadding((6 * activity.resources.displayMetrics.density).toInt(), (6 * activity.resources.displayMetrics.density).toInt(), (6 * activity.resources.displayMetrics.density).toInt(), (6 * activity.resources.displayMetrics.density).toInt())
            theatreTopBar?.addView(settingsBtn)

            val clipContainer = binding.clipButtonContainer 
            originalClipParent = clipContainer.parent as android.view.ViewGroup
            originalClipIndex = originalClipParent?.indexOfChild(clipContainer) ?: -1
            originalClipParams = clipContainer.layoutParams
            originalClipParent?.removeView(clipContainer)
            theatreTopBar?.addView(clipContainer)

            val muteButton = binding.muteButton
            originalMuteParent = muteButton.parent as android.view.ViewGroup
            originalMuteIndex = originalMuteParent?.indexOfChild(muteButton) ?: -1
            originalMuteParams = muteButton.layoutParams
            originalMuteParent?.removeView(muteButton)
            theatreTopBar?.addView(muteButton)
            
            binding.fullscreenButton.visibility = android.view.View.GONE
            binding.theatreModeButton.visibility = android.view.View.GONE
            
            val displayDensity = activity.resources.displayMetrics.density
            val marginParams = android.widget.LinearLayout.LayoutParams(android.widget.LinearLayout.LayoutParams.WRAP_CONTENT, android.widget.LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                marginStart = (12 * displayDensity).toInt()
            }
            clipContainer.layoutParams = marginParams
            muteButton.layoutParams = marginParams
        }

        val emoteCombo = binding.emoteComboContainer
        if (emoteCombo.parent != binding.root) {
             originalEmoteComboParent = emoteCombo.parent as android.view.ViewGroup
             originalEmoteComboIndex = originalEmoteComboParent?.indexOfChild(emoteCombo) ?: -1
             originalEmoteComboParams = emoteCombo.layoutParams
             
             originalEmoteComboParent?.removeView(emoteCombo)
             
             val root = binding.root as android.view.ViewGroup
             val newParams = ConstraintLayout.LayoutParams(ConstraintLayout.LayoutParams.WRAP_CONTENT, ConstraintLayout.LayoutParams.WRAP_CONTENT)
             newParams.topToBottom = theatreTopBar!!.id
             newParams.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
             newParams.topMargin = (16 * activity.resources.displayMetrics.density).toInt()
             newParams.marginEnd = (16 * activity.resources.displayMetrics.density).toInt()
             
             root.addView(emoteCombo, newParams)
             ViewCompat.setElevation(emoteCombo, 155f)
             ViewCompat.setZ(emoteCombo, 155f)
        }

        val floatingEmote = binding.floatingEmoteContainer
        if (floatingEmote.parent != binding.root) {
             originalFloatingEmoteParent = floatingEmote.parent as android.view.ViewGroup
             originalFloatingEmoteIndex = originalFloatingEmoteParent?.indexOfChild(floatingEmote) ?: -1
             originalFloatingEmoteParams = floatingEmote.layoutParams
             
             originalFloatingEmoteParent?.removeView(floatingEmote)
             
             val root = binding.root as android.view.ViewGroup
             val newParams = ConstraintLayout.LayoutParams((120 * activity.resources.displayMetrics.density).toInt(), ConstraintLayout.LayoutParams.MATCH_PARENT)
             newParams.topToTop = ConstraintLayout.LayoutParams.PARENT_ID
             newParams.bottomToBottom = ConstraintLayout.LayoutParams.PARENT_ID
             newParams.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
             
             root.addView(floatingEmote, newParams)
             ViewCompat.setElevation(floatingEmote, 140f) 
             ViewCompat.setZ(floatingEmote, 140f)
        }

        val infoPanel = binding.infoPanel
        if (infoPanel.parent != binding.root) {
            originalInfoPanelParent = infoPanel.parent as android.view.ViewGroup
            originalInfoPanelIndex = originalInfoPanelParent?.indexOfChild(infoPanel) ?: -1
            originalInfoPanelParams = infoPanel.layoutParams
            
            originalInfoPanelParent?.removeView(infoPanel)
            
            val root = binding.root as android.view.ViewGroup
            val newParams = ConstraintLayout.LayoutParams(ConstraintLayout.LayoutParams.MATCH_PARENT, ConstraintLayout.LayoutParams.WRAP_CONTENT)
            newParams.topToBottom = theatreTopBar!!.id
            newParams.startToStart = ConstraintLayout.LayoutParams.PARENT_ID
            newParams.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
            
            root.addView(infoPanel, newParams)
        } else {
             val params = infoPanel.layoutParams as ConstraintLayout.LayoutParams
             params.topToBottom = theatreTopBar!!.id
             params.topToTop = ConstraintLayout.LayoutParams.UNSET
             infoPanel.layoutParams = params
        }
        
        binding.infoPanel.visibility = View.GONE
        binding.infoPanel.bringToFront()
        binding.infoPanel.setBackgroundColor(android.graphics.Color.parseColor("#CC0f0f0f"))
        ViewCompat.setElevation(binding.infoPanel, 150f)
        ViewCompat.setZ(binding.infoPanel, 150f)

        val actionBar = binding.actionBar
        if (actionBar.parent != binding.root) {
            originalActionBarParent = actionBar.parent as android.view.ViewGroup
            originalActionBarIndex = originalActionBarParent?.indexOfChild(actionBar) ?: -1
            originalActionBarParams = actionBar.layoutParams
            
            originalActionBarParent?.removeView(actionBar)
            
            val root = binding.root as android.view.ViewGroup
            val newParams = ConstraintLayout.LayoutParams(ConstraintLayout.LayoutParams.MATCH_PARENT, ConstraintLayout.LayoutParams.WRAP_CONTENT)
            newParams.topToBottom = binding.infoPanel.id
            newParams.startToStart = ConstraintLayout.LayoutParams.PARENT_ID
            newParams.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
            
            root.addView(actionBar, newParams)
        } else {
             val params = actionBar.layoutParams as ConstraintLayout.LayoutParams
             params.topToBottom = binding.infoPanel.id
             actionBar.layoutParams = params
        }

        binding.actionBar.visibility = View.GONE
        binding.actionBar.bringToFront()
        ViewCompat.setElevation(binding.actionBar, 150f)
        ViewCompat.setZ(binding.actionBar, 150f)

        val pinnedGifts = binding.pinnedGiftsBlur 
        if (pinnedGifts.parent != binding.root) {
            originalPinnedGiftsParent = pinnedGifts.parent as android.view.ViewGroup
            originalPinnedGiftsIndex = originalPinnedGiftsParent?.indexOfChild(pinnedGifts) ?: -1
            originalPinnedGiftsParams = pinnedGifts.layoutParams
            
            originalPinnedGiftsParent?.removeView(pinnedGifts)
            
            val root = binding.root as android.view.ViewGroup
            val newParams = ConstraintLayout.LayoutParams(ConstraintLayout.LayoutParams.MATCH_PARENT, ConstraintLayout.LayoutParams.WRAP_CONTENT)
            newParams.topToBottom = theatreTopBar!!.id
            newParams.startToStart = ConstraintLayout.LayoutParams.PARENT_ID
            newParams.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
            
            root.addView(pinnedGifts, newParams)
            ViewCompat.setElevation(pinnedGifts, 150f)
            ViewCompat.setZ(pinnedGifts, 150f)
            pinnedGifts.requestLayout()
        }

        val pinnedContainer = binding.pinnedMessageContainer
        if (pinnedContainer.parent != binding.root) {
            originalPinnedParent = pinnedContainer.parent as android.view.ViewGroup
            originalPinnedIndex = originalPinnedParent?.indexOfChild(pinnedContainer) ?: -1
            originalPinnedParams = pinnedContainer.layoutParams
            
            originalPinnedParent?.removeView(pinnedContainer)
            
            val root = binding.root as android.view.ViewGroup
            val newParams = ConstraintLayout.LayoutParams(ConstraintLayout.LayoutParams.MATCH_PARENT, ConstraintLayout.LayoutParams.WRAP_CONTENT)
            newParams.topToBottom = binding.pinnedGiftsBlur.id
            newParams.startToStart = ConstraintLayout.LayoutParams.PARENT_ID
            newParams.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
            newParams.marginStart = (12 * activity.resources.displayMetrics.density).toInt()
            newParams.marginEnd = (12 * activity.resources.displayMetrics.density).toInt()
            
            root.addView(pinnedContainer, newParams)
        }
        
        val pollContainer = binding.pollContainer
        if (pollContainer.parent != binding.root) {
            originalPollParent = pollContainer.parent as android.view.ViewGroup
            originalPollIndex = originalPollParent?.indexOfChild(pollContainer) ?: -1
            originalPollParams = pollContainer.layoutParams
            
            originalPollParent?.removeView(pollContainer)
            
            val root = binding.root as android.view.ViewGroup
            val newParams = ConstraintLayout.LayoutParams(ConstraintLayout.LayoutParams.MATCH_PARENT, ConstraintLayout.LayoutParams.WRAP_CONTENT)
            newParams.topToBottom = binding.pinnedMessageContainer.id 
            newParams.startToStart = ConstraintLayout.LayoutParams.PARENT_ID
            newParams.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
            newParams.marginStart = (12 * activity.resources.displayMetrics.density).toInt()
            newParams.marginEnd = (12 * activity.resources.displayMetrics.density).toInt()
            
            root.addView(pollContainer, newParams)
        }

        val predictionContainer = binding.predictionContainer
        if (predictionContainer.parent != binding.root) {
            originalPredictionParent = predictionContainer.parent as android.view.ViewGroup
            originalPredictionIndex = originalPredictionParent?.indexOfChild(predictionContainer) ?: -1
            originalPredictionParams = predictionContainer.layoutParams
            
            originalPredictionParent?.removeView(predictionContainer)
            
            val root = binding.root as android.view.ViewGroup
            val newParams = ConstraintLayout.LayoutParams(ConstraintLayout.LayoutParams.MATCH_PARENT, ConstraintLayout.LayoutParams.WRAP_CONTENT)
            newParams.topToBottom = binding.pollContainer.id
            newParams.startToStart = ConstraintLayout.LayoutParams.PARENT_ID
            newParams.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
            newParams.marginStart = (12 * activity.resources.displayMetrics.density).toInt()
            newParams.marginEnd = (12 * activity.resources.displayMetrics.density).toInt()
            
            root.addView(predictionContainer, newParams)
        }

        ViewCompat.setElevation(binding.pinnedMessageContainer, 150f)
        ViewCompat.setZ(binding.pinnedMessageContainer, 150f)
        
        ViewCompat.setElevation(binding.pollContainer, 150f)
        ViewCompat.setZ(binding.pollContainer, 150f)
        
        ViewCompat.setElevation(binding.predictionContainer, 150f)
        ViewCompat.setZ(binding.predictionContainer, 150f)

        setupTheatreModeChatScrollListener()

        fullscreenManager.isFullscreen = true
        updateFullscreenButtonState()

        16f / 9f

        val videoParams = binding.videoContainer.layoutParams as ConstraintLayout.LayoutParams
        originalVideoDimensionRatio = videoParams.dimensionRatio

        // Default: FIT (Width 100%, Height adapted by ratio)
        val targetRatio = if (currentVideoWidth > 0 && currentVideoHeight > 0) {
             "$currentVideoWidth:$currentVideoHeight"
        } else {
             originalVideoDimensionRatio ?: "16:9"
        }

        videoParams.dimensionRatio = targetRatio
        videoParams.width = ConstraintLayout.LayoutParams.MATCH_CONSTRAINT
        videoParams.height = ConstraintLayout.LayoutParams.MATCH_CONSTRAINT
        
        videoParams.matchConstraintPercentHeight = 1.0f
        videoParams.matchConstraintPercentWidth = 1.0f
        
        videoParams.topMargin = (screenHeight * 0.15f).toInt()
        videoParams.bottomMargin = (screenHeight * 0.35f).toInt()
        
        videoParams.topToTop = ConstraintLayout.LayoutParams.PARENT_ID
        videoParams.bottomToBottom = ConstraintLayout.LayoutParams.PARENT_ID
        videoParams.startToStart = ConstraintLayout.LayoutParams.PARENT_ID
        videoParams.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
        
        videoParams.verticalBias = 0.5f 
        
        binding.videoContainer.layoutParams = videoParams
        
        isTheatreFitMode = true
        
        // Auto-switch to Zoom (Fill) mode for Portrait content
        if (currentVideoHeight > 0 && currentVideoHeight > currentVideoWidth) {
             toggleTheatreFitMode()
        }

        val longClickListener = android.view.View.OnLongClickListener {
            toggleTheatreFitMode()
            true
        }
        binding.videoContainer.setOnLongClickListener(longClickListener)
        binding.videoOverlay.setOnLongClickListener(longClickListener)
        binding.theatreBackground.setOnLongClickListener(longClickListener)
        binding.playPauseOverlay.setOnLongClickListener(longClickListener)
        
        binding.theatreBackground.visibility = View.VISIBLE
        binding.theatreBackground.setImageDrawable(null)
        binding.theatreBackground.setBackgroundColor(android.graphics.Color.BLACK)

        binding.theatreBackground.setOnClickListener {
            if (isTheatreMode) {
                activity.handleScreenTap()
            }
        }

        Toast.makeText(activity, R.string.theatre_mode_enabled, Toast.LENGTH_SHORT).show()
    }
    
    private var theatreModeChatCollapsedHeight = 0
    private var theatreModeChatExpandedHeight = 0
    private var chatCollapseHandler: android.os.Handler? = null
    private var chatCollapseRunnable: Runnable? = null
    
    private fun setupTheatreModeChatScrollListener() {
        binding.chatRecyclerView.addOnScrollListener(object : androidx.recyclerview.widget.RecyclerView.OnScrollListener() {
            override fun onScrollStateChanged(recyclerView: androidx.recyclerview.widget.RecyclerView, newState: Int) {
                super.onScrollStateChanged(recyclerView, newState)
                if (!isTheatreMode) return
                if (isTheatreFitMode) return
                
                when (newState) {
                    androidx.recyclerview.widget.RecyclerView.SCROLL_STATE_DRAGGING -> {
                        cancelChatCollapse()
                        expandTheatreModeChat()
                    }
                    androidx.recyclerview.widget.RecyclerView.SCROLL_STATE_IDLE -> {
                        if (chatUiManager.isChatAutoScrollEnabled) {
                            scheduleChatCollapse()
                        }
                    }
                }
            }
        })
    }
    
    private fun expandTheatreModeChat() {
        val chatParams = binding.chatContainer.layoutParams as ConstraintLayout.LayoutParams
        if (chatParams.height == theatreModeChatExpandedHeight) return
        
        val animator = android.animation.ValueAnimator.ofInt(chatParams.height, theatreModeChatExpandedHeight)
        animator.duration = 200
        animator.addUpdateListener { animation ->
            val params = binding.chatContainer.layoutParams as ConstraintLayout.LayoutParams
            params.height = animation.animatedValue as Int
            binding.chatContainer.layoutParams = params
        }
        animator.start()
    }
    
    private fun collapseTheatreModeChat() {
        val chatParams = binding.chatContainer.layoutParams as ConstraintLayout.LayoutParams
        if (chatParams.height == theatreModeChatCollapsedHeight) return
        
        val animator = android.animation.ValueAnimator.ofInt(chatParams.height, theatreModeChatCollapsedHeight)
        animator.duration = 200
        animator.addUpdateListener { animation ->
            val params = binding.chatContainer.layoutParams as ConstraintLayout.LayoutParams
            params.height = animation.animatedValue as Int
            binding.chatContainer.layoutParams = params
        }
        animator.start()
    }
    
    private fun scheduleChatCollapse() {
        cancelChatCollapse()
        chatCollapseHandler = android.os.Handler(android.os.Looper.getMainLooper())
        chatCollapseRunnable = Runnable {
            if (isTheatreMode) {
                collapseTheatreModeChat()
            }
        }
        chatCollapseHandler?.postDelayed(chatCollapseRunnable!!, 3000)
        
        // Chat panel padding stays 0 in theatre mode.
        activity.channelUiManager.updateChatPaddingForPanels(false)
    }
    
    private fun cancelChatCollapse() {
        chatCollapseRunnable?.let { chatCollapseHandler?.removeCallbacks(it) }
        chatCollapseRunnable = null
        chatCollapseHandler = null
    }

    fun exitTheatreMode() {
        if (!isTheatreMode) return

        cancelChatCollapse()
        
        activity.setupChatContainerInsetsListener()
        
        removeTheatreModeKeyboardListener()
        binding.chatInputRoot.translationY = 0f
        binding.quickEmoteRecyclerView.translationY = 0f
        
        binding.chatContainer.clipChildren = true
        binding.chatContainer.clipToPadding = true
        binding.root.clipChildren = true
        binding.playerScreenContainer.clipChildren = true
        
        binding.playerSeekBar.visibility = View.VISIBLE

        isTheatreMode = false

        // Force portrait so the rotation fires even when held in landscape (SENSOR would keep the window landscape).
        activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_PORTRAIT

        // After layout settles, restore USER so the user can freely rotate again.
        binding.root.postDelayed({
            if (activity.isRotationAllowed()) {
                activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_USER
            } else {
                activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
            }
        }, 1000)

        if (originalVideoDimensionRatio != null) {
            val videoParams = binding.videoContainer.layoutParams as ConstraintLayout.LayoutParams
            videoParams.dimensionRatio = originalVideoDimensionRatio
            videoParams.width = ConstraintLayout.LayoutParams.MATCH_PARENT
            videoParams.height = ConstraintLayout.LayoutParams.MATCH_CONSTRAINT
            binding.videoContainer.layoutParams = videoParams
        }
        
        binding.videoContainer.setOnLongClickListener(null)
        binding.videoOverlay.setOnLongClickListener(null)
        binding.theatreBackground.setOnLongClickListener(null)
        binding.playPauseOverlay.setOnLongClickListener(null)
        binding.theatreBackground.setOnClickListener(null)
        binding.theatreBackground.visibility = View.GONE

        WindowInsetsControllerCompat(activity.window, activity.window.decorView).show(WindowInsetsCompat.Type.systemBars())
        
        activity.updateNavigationBarColor(true)

        binding.fullscreenButton.visibility = View.VISIBLE
        binding.theatreModeButton.visibility = View.VISIBLE

        val infoPanel = binding.infoPanel
        val rootGroup = binding.root as android.view.ViewGroup
        
        if (originalInfoPanelParent != null && infoPanel.parent == rootGroup) {
            rootGroup.removeView(infoPanel)
            val parent = originalInfoPanelParent!!
            try {
                val safeIndex = if (originalInfoPanelIndex >= 0 && originalInfoPanelIndex <= parent.childCount) originalInfoPanelIndex else -1
                parent.addView(infoPanel, safeIndex, originalInfoPanelParams)
            } catch (e: Exception) {
                Log.e("FullscreenToggleManager", "Failed to restore InfoPanel at index $originalInfoPanelIndex", e)
                parent.addView(infoPanel, originalInfoPanelParams)
            }
        }
        originalInfoPanelParent = null
        binding.infoPanel.background = null // glass again (ChatDock.setOverlayMode)

        val actionBar = binding.actionBar
        if (originalActionBarParent != null && actionBar.parent == rootGroup) {
            rootGroup.removeView(actionBar)
            val parent = originalActionBarParent!!
            try {
                val safeIndex = if (originalActionBarIndex >= 0 && originalActionBarIndex <= parent.childCount) originalActionBarIndex else -1
                parent.addView(actionBar, safeIndex, originalActionBarParams)
            } catch (e: Exception) {
                Log.e("FullscreenToggleManager", "Failed to restore ActionBar at index $originalActionBarIndex", e)
                parent.addView(actionBar, originalActionBarParams)
            }
        }
        originalActionBarParent = null
        binding.actionBar.background = null

        val pinnedGifts = binding.pinnedGiftsBlur
        if (originalPinnedGiftsParent != null && pinnedGifts.parent == rootGroup) {
            rootGroup.removeView(pinnedGifts)
            val parent = originalPinnedGiftsParent!!
            val safeIndex = if (originalPinnedGiftsIndex in 0..parent.childCount) originalPinnedGiftsIndex else -1
            parent.addView(pinnedGifts, safeIndex, originalPinnedGiftsParams)
        }
        originalPinnedGiftsParent = null
        val displayDensity = activity.resources.displayMetrics.density
        ViewCompat.setElevation(pinnedGifts, 10f * displayDensity) 
        ViewCompat.setZ(pinnedGifts, 0f)
        pinnedGifts.background = null

        val pinnedContainer = binding.pinnedMessageContainer
        if (originalPinnedParent != null && pinnedContainer.parent == rootGroup) {
            rootGroup.removeView(pinnedContainer)
            val parent = originalPinnedParent!!
            try {
                val safeIndex = if (originalPinnedIndex >= 0 && originalPinnedIndex <= parent.childCount) originalPinnedIndex else -1
                parent.addView(pinnedContainer, safeIndex, originalPinnedParams)
            } catch (e: Exception) {
                Log.e("FullscreenToggleManager", "Failed to restore PinnedMessage at index $originalPinnedIndex", e)
                parent.addView(pinnedContainer, originalPinnedParams)
            }
        }
        originalPinnedParent = null

        val pollContainer = binding.pollContainer
        if (originalPollParent != null && pollContainer.parent == rootGroup) {
            rootGroup.removeView(pollContainer)
            val parent = originalPollParent!!
            try {
                val safeIndex = if (originalPollIndex >= 0 && originalPollIndex <= parent.childCount) originalPollIndex else -1
                parent.addView(pollContainer, safeIndex, originalPollParams)
            } catch (e: Exception) {
                Log.e("FullscreenToggleManager", "Failed to restore Poll at index $originalPollIndex", e)
                parent.addView(pollContainer, originalPollParams)
            }
        }
        originalPollParent = null

        val predictionContainer = binding.predictionContainer
        if (originalPredictionParent != null && predictionContainer.parent == rootGroup) {
            rootGroup.removeView(predictionContainer)
            val parent = originalPredictionParent!!
            try {
                val safeIndex = if (originalPredictionIndex >= 0 && originalPredictionIndex <= parent.childCount) originalPredictionIndex else -1
                parent.addView(predictionContainer, safeIndex, originalPredictionParams)
            } catch (e: Exception) {
                Log.e("FullscreenToggleManager", "Failed to restore Prediction at index $originalPredictionIndex", e)
                parent.addView(predictionContainer, originalPredictionParams)
            }
        }
        originalPredictionParent = null

        // Restore top bar buttons in reverse order of removal, so child indices stay valid.
        val muteButton = binding.muteButton
        if (originalMuteParent != null && muteButton.parent == theatreTopBar) {
            theatreTopBar?.removeView(muteButton)
            val parent = originalMuteParent!!
            try {
                val safeIndex = if (originalMuteIndex >= 0 && originalMuteIndex <= parent.childCount) originalMuteIndex else -1
                parent.addView(muteButton, safeIndex, originalMuteParams)
            } catch (e: Exception) {
                Log.e("FullscreenToggleManager", "Failed to restore MuteButton", e)
                parent.addView(muteButton, originalMuteParams)
            }
        }
        originalMuteParent = null

        val clipContainer = binding.clipButtonContainer 
        if (originalClipParent != null && clipContainer.parent == theatreTopBar) {
            theatreTopBar?.removeView(clipContainer)
            val parent = originalClipParent!!
            try {
                val safeIndex = if (originalClipIndex >= 0 && originalClipIndex <= parent.childCount) originalClipIndex else -1
                parent.addView(clipContainer, safeIndex, originalClipParams)
            } catch (e: Exception) {
                Log.e("FullscreenToggleManager", "Failed to restore ClipButton", e)
                parent.addView(clipContainer, originalClipParams)
            }
        }
        originalClipParent = null

        val settingsBtn = binding.videoSettingsButton
        if (originalSettingsParent != null && settingsBtn.parent == theatreTopBar) {
            theatreTopBar?.removeView(settingsBtn)
            val parent = originalSettingsParent!!
            try {
                settingsBtn.setPadding((8 * displayDensity).toInt(), (8 * displayDensity).toInt(), (8 * displayDensity).toInt(), (8 * displayDensity).toInt())

                val safeIndex = if (originalSettingsIndex >= 0 && originalSettingsIndex <= parent.childCount) originalSettingsIndex else -1
                parent.addView(settingsBtn, safeIndex, originalSettingsParams)
            } catch (e: Exception) {
                Log.e("FullscreenToggleManager", "Failed to restore SettingsButton", e)
                parent.addView(settingsBtn, originalSettingsParams)
            }
        }
        originalSettingsParent = null
        
        val qualityBadge = binding.videoQualityBadge
        if (originalQualityParent != null && qualityBadge.parent == theatreTopBar) {
            theatreTopBar?.removeView(qualityBadge)
            val parent = originalQualityParent!!
            try {
                val safeIndex = if (originalQualityIndex >= 0 && originalQualityIndex <= parent.childCount) originalQualityIndex else -1
                parent.addView(qualityBadge, safeIndex, originalQualityParams)
            } catch (e: Exception) {
                 Log.e("FullscreenToggleManager", "Failed to restore QualityBadge", e)
                 parent.addView(qualityBadge, originalQualityParams)
            }
        }
        originalQualityParent = null

        val timeBadge = binding.streamTimeBadge
        if (originalTimeParent != null && timeBadge.parent == theatreTopBar) {
            theatreTopBar?.removeView(timeBadge)
             val parent = originalTimeParent!!
            try {
                val safeIndex = if (originalTimeIndex >= 0 && originalTimeIndex <= parent.childCount) originalTimeIndex else -1
                parent.addView(timeBadge, safeIndex, originalTimeParams)
            } catch (e: Exception) {
                Log.e("FullscreenToggleManager", "Failed to restore TimeBadge", e)
                parent.addView(timeBadge, originalTimeParams)
            }
        }
        originalTimeParent = null
        
        val uptimeDivider = binding.uptimeDivider
        if (originalDividerParent != null && uptimeDivider.parent == theatreTopBar) {
            theatreTopBar?.removeView(uptimeDivider)
            val parent = originalDividerParent!!
            try {
                val safeIndex = if (originalDividerIndex >= 0 && originalDividerIndex <= parent.childCount) originalDividerIndex else -1
                parent.addView(uptimeDivider, safeIndex, originalDividerParams)
                uptimeDivider.visibility = View.VISIBLE 
            } catch (e: Exception) {
                Log.e("FullscreenToggleManager", "Failed to restore UptimeDivider", e)
                parent.addView(uptimeDivider, originalDividerParams)
            }
        }
        originalDividerParent = null
        
        val viewerLayout = binding.viewerLayout
        if (originalViewerParent != null && viewerLayout.parent == theatreTopBar) {
            theatreTopBar?.removeView(viewerLayout)
            val parent = originalViewerParent!!
            try {
                val safeIndex = if (originalViewerIndex >= 0 && originalViewerIndex <= parent.childCount) originalViewerIndex else -1
                parent.addView(viewerLayout, safeIndex, originalViewerParams)
            } catch (e: Exception) {
                Log.e("FullscreenToggleManager", "Failed to restore Viewer", e)
                parent.addView(viewerLayout, originalViewerParams)
            }
        }
        originalViewerParent = null

        val emoteCombo = binding.emoteComboContainer
        if (originalEmoteComboParent != null && emoteCombo.parent == rootGroup) {
            rootGroup.removeView(emoteCombo)
            val parent = originalEmoteComboParent!!
            try {
                val safeIndex = if (originalEmoteComboIndex >= 0 && originalEmoteComboIndex <= parent.childCount) originalEmoteComboIndex else -1
                parent.addView(emoteCombo, safeIndex, originalEmoteComboParams)
            } catch (e: Exception) {
                Log.e("FullscreenToggleManager", "Failed to restore EmoteCombo at index $originalEmoteComboIndex", e)
                parent.addView(emoteCombo, originalEmoteComboParams)
            }
        }
        originalEmoteComboParent = null

        val floatingEmote = binding.floatingEmoteContainer
        if (originalFloatingEmoteParent != null && floatingEmote.parent == rootGroup) {
            rootGroup.removeView(floatingEmote)
            val parent = originalFloatingEmoteParent!!
            try {
                val safeIndex = if (originalFloatingEmoteIndex >= 0 && originalFloatingEmoteIndex <= parent.childCount) originalFloatingEmoteIndex else -1
                parent.addView(floatingEmote, safeIndex, originalFloatingEmoteParams)
            } catch (e: Exception) {
                Log.e("FullscreenToggleManager", "Failed to restore FloatingEmote at index $originalFloatingEmoteIndex", e)
                parent.addView(floatingEmote, originalFloatingEmoteParams)
            }
        }
        originalFloatingEmoteParent = null

        if (theatreTopBar != null) {
            rootGroup.removeView(theatreTopBar)
            theatreTopBar = null
        }

        ViewCompat.setElevation(binding.pinnedMessageContainer, 0f)
        ViewCompat.setZ(binding.pinnedMessageContainer, 0f)
        
        ViewCompat.setElevation(binding.pollContainer, 0f)
        ViewCompat.setZ(binding.pollContainer, 0f)
        
        ViewCompat.setElevation(binding.predictionContainer, 0f)
        ViewCompat.setZ(binding.predictionContainer, 0f)

        ViewCompat.setElevation(binding.infoPanel, 0f)
        ViewCompat.setZ(binding.infoPanel, 0f)
        
        ViewCompat.setElevation(binding.actionBar, 10f * displayDensity)
        ViewCompat.setZ(binding.actionBar, 10f * displayDensity)

        binding.actionBar.visibility = if (vodManager.currentPlaybackMode != dev.xacnio.kciktv.mobile.ui.player.VodManager.PlaybackMode.LIVE) View.GONE else View.VISIBLE
        binding.infoPanel.visibility = View.VISIBLE

        val videoParams = binding.videoContainer.layoutParams as ConstraintLayout.LayoutParams
        videoParams.width = 0
        videoParams.height = 0
        videoParams.dimensionRatio = "H,16:9"
        videoParams.topToTop = ConstraintLayout.LayoutParams.PARENT_ID
        videoParams.bottomToBottom = ConstraintLayout.LayoutParams.PARENT_ID
        videoParams.verticalBias = 0.0f
        videoParams.startToStart = ConstraintLayout.LayoutParams.PARENT_ID
        videoParams.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
        videoParams.topMargin = 0
        binding.videoContainer.layoutParams = videoParams

        val chatParams = binding.chatContainer.layoutParams as ConstraintLayout.LayoutParams
        chatParams.topToTop = ConstraintLayout.LayoutParams.UNSET
        chatParams.topToBottom = R.id.videoContainer
        chatParams.bottomToBottom = ConstraintLayout.LayoutParams.PARENT_ID
        chatParams.startToStart = ConstraintLayout.LayoutParams.PARENT_ID
        chatParams.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
        chatParams.width = 0
        chatParams.height = 0
        chatParams.matchConstraintPercentHeight = 1f
        chatParams.bottomMargin = 0
        binding.chatContainer.layoutParams = chatParams

        binding.chatContainer.setBackgroundColor(Color.parseColor("#0f0f0f"))
        ViewCompat.setElevation(binding.chatContainer, 0f)
        ViewCompat.setZ(binding.chatContainer, 0f)
        
        binding.chatContainer.setPadding(
            binding.chatContainer.paddingLeft,
            binding.chatContainer.paddingTop,
            binding.chatContainer.paddingRight,
            0
        )

        binding.chatListContainer.setBackgroundColor(android.graphics.Color.TRANSPARENT)
        binding.chatInputRoot.background = null
        activity.chatDock.setOverlayMode(false)
        binding.chatInput.setBackgroundResource(dev.xacnio.kciktv.R.drawable.bg_chat_field)
        
        val chatInputParams = binding.chatInputRoot.layoutParams as ConstraintLayout.LayoutParams
        chatInputParams.bottomMargin = 0
        binding.chatInputRoot.layoutParams = chatInputParams
        ViewCompat.setElevation(binding.chatInputRoot, 0f)
        ViewCompat.setZ(binding.chatInputRoot, 0f)
        ViewCompat.setElevation(binding.quickEmoteRecyclerView, 0f)
        ViewCompat.setZ(binding.quickEmoteRecyclerView, 0f)
        
        val returnLiveBtn = binding.returnToLiveButton
        if (originalReturnLiveParent != null) {
            (returnLiveBtn.parent as? android.view.ViewGroup)?.removeView(returnLiveBtn)
            val parent = originalReturnLiveParent!!
            try {
                val safeIndex = if (originalReturnLiveIndex >= 0 && originalReturnLiveIndex <= parent.childCount) originalReturnLiveIndex else -1
                parent.addView(returnLiveBtn, safeIndex, originalReturnLiveParams)
            } catch (e: Exception) {
                 parent.addView(returnLiveBtn, originalReturnLiveParams)
            }
        }
        originalReturnLiveParent = null
        
        binding.quickEmoteRecyclerView.setBackgroundColor(android.graphics.Color.TRANSPARENT)
        
        binding.theatreBottomGradient.visibility = View.GONE

        val overlay = binding.videoOverlay
        val root = binding.root as android.view.ViewGroup
        
        if (originalOverlayParent != null && overlay.parent == root) {
            root.removeView(overlay)
            val parent = originalOverlayParent!!
            try {
                val safeIndex = if (originalOverlayIndex >= 0 && originalOverlayIndex <= parent.childCount) originalOverlayIndex else -1
                parent.addView(overlay, safeIndex, originalOverlayParams)
            } catch (e: Exception) {
                Log.e("FullscreenToggleManager", "Failed to restore Overlay at index $originalOverlayIndex", e)
                parent.addView(overlay, originalOverlayParams)
            }
        } else if (overlay.parent == root) {
            // Fallback if original parent lost but it is at root
             val overlayParams = android.widget.FrameLayout.LayoutParams(
                android.widget.FrameLayout.LayoutParams.MATCH_PARENT, 
                android.widget.FrameLayout.LayoutParams.MATCH_PARENT
            )
            overlayParams.gravity = android.view.Gravity.BOTTOM
            overlay.layoutParams = overlayParams
        }
        originalOverlayParent = null
        
        if (binding.videoOverlay.layoutParams is android.widget.FrameLayout.LayoutParams) {
            val overlayParams = binding.videoOverlay.layoutParams as android.widget.FrameLayout.LayoutParams
            overlayParams.width = android.widget.FrameLayout.LayoutParams.MATCH_PARENT
            overlayParams.gravity = android.view.Gravity.BOTTOM
            binding.videoOverlay.layoutParams = overlayParams
        }
        
        binding.videoOverlay.background = null
        ViewCompat.setElevation(binding.videoOverlay, 0f)
        ViewCompat.setZ(binding.videoOverlay, 0f)
        binding.videoOverlay.isClickable = false
        
        // mobileHeader stays GONE while the player is active; it's restored when navigating away.
        binding.infoPanel.visibility = View.VISIBLE
        
        binding.actionBar.visibility = if (vodManager.currentPlaybackMode != dev.xacnio.kciktv.mobile.ui.player.VodManager.PlaybackMode.LIVE) View.GONE else View.VISIBLE
        
        // Above the chat container (elevation 0).
        ViewCompat.setElevation(binding.infoPanel, 100f)
        ViewCompat.setZ(binding.infoPanel, 100f)
        binding.infoPanel.translationY = 0f

        // Post so the layout update runs after the current frame.
        binding.root.post {
             binding.playerScreenContainer.requestLayout()
             binding.root.requestLayout()
             binding.infoPanel.requestLayout()
             
             // Force controls visible, or UI hidden in theatre mode can stay hidden.
             binding.videoOverlay.visibility = android.view.View.VISIBLE
             binding.videoOverlay.alpha = 1f
             
             binding.infoPanel.visibility = android.view.View.VISIBLE
             
             activity.channelUiManager.updateChatPaddingForPanels(false)
        }
        
        isTheatreMode = false
        fullscreenManager.isFullscreen = false
        updateFullscreenButtonState()
        
        Log.d("FullscreenToggleManager", "exitTheatreMode: Updating PiP UI to re-enable auto-PiP")
        activity.updatePiPUi()

        // Re-apply the audio-only placeholder/shrink — the video container restore above resets it.
        activity.playerManager.updateAudioOnlyVisual(activity.playerManager.isAudioOnlyActive)
    }

    /** Animates the next layout changes; skipped mid-rotation, where it would jitter against the window rotation animation. */
    private fun runFullscreenLayoutTransition(entering: Boolean) {
        try {
            val root = binding.root as? ViewGroup ?: return
            if (!root.isAttachedToWindow) return
            val transition = AutoTransition().apply {
                duration = if (entering) 260L else 220L
                interpolator = AccelerateDecelerateInterpolator()
                // Avoid animating the surface-view container's children — IVS player surface
                // doesn't react well to bounds animation while decoding.
                excludeChildren(binding.playerView, true)
            }
            TransitionManager.beginDelayedTransition(root, transition)
        } catch (e: Exception) {
            Log.w("FullscreenToggleManager", "transition setup failed: ${e.message}")
        }
    }

    fun enterFullscreen() {
        if (isTheatreMode) {
            exitTheatreMode()
        }

        val isTablet = activity.isTabletOrLargeWindow()

        val isCurrentlyLandscape = activity.resources.configuration.orientation ==
                android.content.res.Configuration.ORIENTATION_LANDSCAPE
        if (isTablet || isCurrentlyLandscape) {
            runFullscreenLayoutTransition(entering = true)
        }

        // Phones: 180-degree landscape flip only with system auto-rotate on; tablets: full sensor.
        if (isTablet) {
            activity.setAllowedOrientation()
        } else {
            val autoRotateEnabled = android.provider.Settings.System.getInt(
                activity.contentResolver,
                android.provider.Settings.System.ACCELEROMETER_ROTATION,
                0
            ) == 1
            
            if (autoRotateEnabled) {
                activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
            } else {
                activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE
            }
        }

        val windowInsetsController = WindowInsetsControllerCompat(activity.window, activity.window.decorView)
        windowInsetsController.hide(WindowInsetsCompat.Type.systemBars())
        windowInsetsController.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE

        // Reset playerScreenContainer padding (system bars are hidden in fullscreen)
        binding.playerScreenContainer.setPadding(0, 0, 0, 0)

        binding.chatContainer.visibility = View.GONE
        binding.actionBar.visibility = View.GONE
        binding.infoPanel.visibility = View.GONE
        binding.theatreModeButton.visibility = View.GONE

        val params = binding.videoContainer.layoutParams as ConstraintLayout.LayoutParams
        params.dimensionRatio = null
        params.width = ConstraintLayout.LayoutParams.MATCH_PARENT
        params.height = ConstraintLayout.LayoutParams.MATCH_PARENT
        // Clear any margins left from theatre mode
        params.topMargin = 0
        params.bottomMargin = 0
        params.marginStart = 0
        params.marginEnd = 0
        params.verticalBias = 0.5f
        binding.videoContainer.layoutParams = params

        fullscreenManager.isFullscreen = true
        updateFullscreenButtonState()

        if (isSideChatVisible) {
            cleanupSideChat()
        }
    }

    /** [forceCleanReset] always resets to portrait without re-applying split screen (used by playChannel). */
    fun exitFullscreen(forceCleanReset: Boolean = false) {
        if (isTheatreMode) {
            exitTheatreMode()
            return
        }

        val isTablet = activity.resources.configuration.smallestScreenWidthDp >= 720
        
        val isVisuallyLandscape = binding.root.width > binding.root.height
        val needsPhysicalRotation = !isTablet && isVisuallyLandscape && !forceCleanReset

        if (needsPhysicalRotation) {
            WindowInsetsControllerCompat(activity.window, activity.window.decorView).show(WindowInsetsCompat.Type.systemBars())
            
            activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_PORTRAIT

            if (activity.isRotationAllowed()) {
                binding.root.postDelayed({
                    activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_USER
                }, 2000)
            }
            return // onConfigurationChanged runs the second layout pass
        } else if (isTablet) {
            activity.setAllowedOrientation()
            if (isVisuallyLandscape && !isSideChatVisible && !isTheatreMode) {
                showSideChat(skipAnimation = true)
            }
            fullscreenManager.isFullscreen = false
            updateFullscreenButtonState()
            activity.playerManager.updateAudioOnlyVisual(activity.playerManager.isAudioOnlyActive)
            return
        }

        val transitionTargets = listOf(
            binding.root,
            binding.playerScreenContainer,
            binding.actionBar,
            binding.chatContainer,
            binding.infoPanel
        )
        val savedTransitions = transitionTargets.map { it.layoutTransition }
        transitionTargets.forEach { it.layoutTransition = null }

        applyPortraitLayout()
        cleanupSideChat()
        WindowInsetsControllerCompat(activity.window, activity.window.decorView).show(WindowInsetsCompat.Type.systemBars())
        ViewCompat.requestApplyInsets(binding.playerScreenContainer)
        binding.chatContainer.visibility = View.VISIBLE
        binding.actionBar.visibility = if (vodManager.currentPlaybackMode != dev.xacnio.kciktv.mobile.ui.player.VodManager.PlaybackMode.LIVE) View.GONE else View.VISIBLE
        binding.infoPanel.visibility = View.VISIBLE
        binding.theatreModeButton.visibility = View.VISIBLE
        activity.channelUiManager.updateChatPaddingForPanels(false)
        fullscreenManager.isFullscreen = false
        updateFullscreenButtonState()
        activity.playerManager.updateAudioOnlyVisual(activity.playerManager.isAudioOnlyActive)

        binding.root.post {
            transitionTargets.forEachIndexed { i, v -> v.layoutTransition = savedTransitions[i] }
        }
    }

    fun applyPortraitLayout() {
        val params = binding.videoContainer.layoutParams as ConstraintLayout.LayoutParams
        params.dimensionRatio = "H,16:9"
        params.width = 0
        params.height = 0
        params.startToStart = ConstraintLayout.LayoutParams.PARENT_ID
        params.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
        params.topToTop = ConstraintLayout.LayoutParams.PARENT_ID
        params.bottomToBottom = ConstraintLayout.LayoutParams.PARENT_ID
        params.verticalBias = 0.0f
        params.endToStart = ConstraintLayout.LayoutParams.UNSET
        binding.videoContainer.layoutParams = params
    }

    fun restoreRotationAnimation() {
        try {
            val attrs = activity.window.attributes
            attrs.rotationAnimation = WindowManager.LayoutParams.ROTATION_ANIMATION_ROTATE
            activity.window.attributes = attrs
        } catch (e: Exception) {
            Log.w("FullscreenToggleManager", "restoreRotationAnimation: ${e.message}")
        }
    }

    fun updateFullscreenButtonState() {
        val iconRes = if (activity.isFullscreen) R.drawable.ic_fullscreen_exit else R.drawable.ic_fullscreen
        binding.fullscreenButton.setImageResource(iconRes)
    }

    fun toggleSideChat() {
        if (isSideChatVisible) {
            hideSideChat()
        } else {
            showSideChat()
        }
    }

    fun showSideChat(skipAnimation: Boolean = false) {
        // Use actual root dimensions for landscape detection (more reliable than configuration)
        val checkWidth = binding.root.width
        val checkHeight = binding.root.height
        val isLandscape = if (checkWidth > 0 && checkHeight > 0) {
            checkWidth > checkHeight
        } else {
            activity.resources.configuration.orientation == android.content.res.Configuration.ORIENTATION_LANDSCAPE
        }
        
        android.util.Log.d("FullscreenToggle", "showSideChat: isLandscape=$isLandscape, isSideChatVisible=$isSideChatVisible, isTheatreMode=$isTheatreMode, root=${checkWidth}x${checkHeight}")
        
        // Side-by-side split is only for landscape tablet mode.
        if (isSideChatVisible || !isLandscape || isTheatreMode) return
        
        val displayMetrics = activity.resources.displayMetrics
        var rootWidth = checkWidth

        // If dimensions are zero (stale after rotate) use display metrics as a reliable fallback
        if (rootWidth == 0) rootWidth = displayMetrics.widthPixels
        
        val chat = binding.chatContainer
        val isTablet = activity.isTabletOrLargeWindow()
        
        originalChatParent = chat.parent as? android.view.ViewGroup
        originalChatIndex = originalChatParent?.indexOfChild(chat) ?: -1
        originalChatParams = chat.layoutParams
        
        originalChatParent?.removeView(chat)
        
        binding.sideChatContainer.visibility = View.VISIBLE
        binding.sideChatContainer.addView(chat)
        
        val chatParams = if (isTablet) {
            android.widget.LinearLayout.LayoutParams(
                android.widget.LinearLayout.LayoutParams.MATCH_PARENT,
                0,
                1.0f
            )
        } else {
            android.widget.LinearLayout.LayoutParams(
                android.widget.LinearLayout.LayoutParams.MATCH_PARENT,
                android.widget.LinearLayout.LayoutParams.MATCH_PARENT
            )
        }
        chat.layoutParams = chatParams
        chat.visibility = View.VISIBLE

        if (isTablet) {
            val actionBar = binding.actionBar
            if (actionBar.parent != binding.sideChatContainer) {
                originalActionBarParent = actionBar.parent as? android.view.ViewGroup
                originalActionBarIndex = originalActionBarParent?.indexOfChild(actionBar) ?: -1
                originalActionBarParams = actionBar.layoutParams
                
                originalActionBarParent?.removeView(actionBar)
                binding.sideChatContainer.addView(actionBar, 0)
                
                val aParams = android.widget.LinearLayout.LayoutParams(
                    android.widget.LinearLayout.LayoutParams.MATCH_PARENT,
                    (44 * activity.resources.displayMetrics.density).toInt()
                )
                actionBar.layoutParams = aParams
                actionBar.visibility = View.VISIBLE
                isActionBarReparentedToSide = true
            }
        }
        
        // Ensure background is solid for tablets (split view feel), semi-transparent for phones
        if (isTablet) {
            chat.setBackgroundColor(android.graphics.Color.parseColor("#0f0f0f"))
            binding.sideChatContainer.setBackgroundColor(android.graphics.Color.parseColor("#0f0f0f"))
            binding.sideChatContainer.elevation = 0f
            binding.infoPanel.visibility = View.VISIBLE
            
            activity.chatRulesManager.updateContainer(binding.sideChatContainer)
        } else {
            chat.setBackgroundColor(android.graphics.Color.parseColor("#FF0F0F0F"))
            // Restore elevation for phones as it's an overlay there
            val density = activity.resources.displayMetrics.density
            binding.sideChatContainer.elevation = 180f * density
        }
        
        // Attach touch listener to chat so we can swipe it away too
        chat.setOnTouchListener { _, event ->
             activity.playerGestureManager.playerGestureDetector.onTouchEvent(event)
             false
        }
        
        isSideChatVisible = true
        
        val chatWidth = if (isTablet) {
            (400 * displayMetrics.density).toInt()
        } else {
            (350 * displayMetrics.density).toInt()
        }
        
        binding.sideChatContainer.layoutParams.width = chatWidth
        
        val videoParams = binding.videoContainer.layoutParams as ConstraintLayout.LayoutParams
        
        if (isTablet) {
            // For tablets, we maintain 16:9 ratio so info bar is visible below on the left
            videoParams.dimensionRatio = "H,16:9"
            videoParams.height = 0 // MATCH_CONSTRAINT
            videoParams.bottomToBottom = ConstraintLayout.LayoutParams.PARENT_ID
            videoParams.verticalBias = 0.0f
        } else {
            videoParams.dimensionRatio = null
            videoParams.height = 0 // MATCH_CONSTRAINT (Fill height)
            videoParams.bottomToBottom = ConstraintLayout.LayoutParams.PARENT_ID
            videoParams.verticalBias = 0.5f
        }
        
        videoParams.width = rootWidth // Start full width
        videoParams.startToStart = ConstraintLayout.LayoutParams.PARENT_ID
        videoParams.endToStart = ConstraintLayout.LayoutParams.UNSET 
        videoParams.endToEnd = ConstraintLayout.LayoutParams.UNSET
        videoParams.topToTop = ConstraintLayout.LayoutParams.PARENT_ID
        
        binding.videoContainer.layoutParams = videoParams

        if (skipAnimation) {
            binding.sideChatContainer.translationX = 0f
            if (isTablet) {
                videoParams.width = rootWidth - chatWidth
            } else {
                videoParams.width = 0 // MATCH_CONSTRAINT
            }
            videoParams.endToStart = R.id.sideChatContainer
            videoParams.endToEnd = ConstraintLayout.LayoutParams.UNSET
            binding.videoContainer.layoutParams = videoParams
            return
        }

        binding.sideChatContainer.translationX = chatWidth.toFloat()
        
        val animator = android.animation.ValueAnimator.ofFloat(0f, 1f)
        animator.duration = 300
        animator.interpolator = android.view.animation.DecelerateInterpolator()
        
        animator.addUpdateListener { animation ->
            val fraction = animation.animatedFraction
            
            val newWidth = (rootWidth - (chatWidth * fraction)).toInt()
            val vParams = binding.videoContainer.layoutParams as ConstraintLayout.LayoutParams
            if (vParams.width != newWidth) {
                vParams.width = newWidth
                if (isTablet) {
                    vParams.dimensionRatio = "H,16:9"
                    vParams.height = 0
                } else {
                    vParams.dimensionRatio = null
                    vParams.height = 0 // MATCH_CONSTRAINT
                    vParams.bottomToBottom = ConstraintLayout.LayoutParams.PARENT_ID
                }
                binding.videoContainer.layoutParams = vParams
            }
            
            val translation = chatWidth * (1 - fraction)
            binding.sideChatContainer.translationX = translation
        }
        
        animator.addListener(object : android.animation.AnimatorListenerAdapter() {
            override fun onAnimationEnd(animation: android.animation.Animator) {
                // Finalize constraints to ensure child views (InfoPanel) resize correctly
                val vParams = binding.videoContainer.layoutParams as ConstraintLayout.LayoutParams
                if (isTablet) {
                    vParams.width = rootWidth - chatWidth
                } else {
                    vParams.width = 0 // MATCH_CONSTRAINT
                }
                vParams.endToStart = R.id.sideChatContainer
                vParams.endToEnd = ConstraintLayout.LayoutParams.UNSET
                
                if (!isTablet) {
                    vParams.height = 0 // MATCH_CONSTRAINT
                    vParams.bottomToBottom = ConstraintLayout.LayoutParams.PARENT_ID
                }
                
                binding.videoContainer.layoutParams = vParams
            }
        })
        
        animator.start()
        
        // Force chat padding to 0 for phones to avoid gaps from overlay
        if (!isTablet) {
            activity.chatDock.setTopInset(0)
        }
    }

    fun hideSideChat() {
        if (!isSideChatVisible) return
        
        val chat = binding.chatContainer
        val isTablet = activity.resources.getBoolean(R.bool.is_tablet)
        
        val displayMetrics = activity.resources.displayMetrics
        var rootWidth = binding.root.width
        if (rootWidth == 0) rootWidth = displayMetrics.widthPixels

        val chatWidth = binding.sideChatContainer.width.takeIf { it > 0 }
            ?: (350 * displayMetrics.density).toInt()
            
        val currentVideoWidth = binding.videoContainer.width
        
        val animator = android.animation.ValueAnimator.ofFloat(0f, 1f)
        animator.duration = 250
        animator.interpolator = android.view.animation.AccelerateInterpolator()
        
        animator.addUpdateListener { animation ->
            val fraction = animation.animatedFraction
            
            val newWidth = (currentVideoWidth + ((rootWidth - currentVideoWidth) * fraction)).toInt()
            val params = binding.videoContainer.layoutParams as ConstraintLayout.LayoutParams
            if (params.width != newWidth) {
                params.width = newWidth
                if (isTablet) {
                    params.dimensionRatio = "H,16:9"
                    params.height = 0
                } else {
                    params.dimensionRatio = null
                    params.height = 0 // MATCH_CONSTRAINT
                    params.bottomToBottom = ConstraintLayout.LayoutParams.PARENT_ID
                }
                binding.videoContainer.layoutParams = params
            }
            
            val translation = chatWidth * fraction
            binding.sideChatContainer.translationX = translation
        }
        
        animator.addListener(object : android.animation.AnimatorListenerAdapter() {
            override fun onAnimationEnd(animation: android.animation.Animator) {
                binding.sideChatContainer.visibility = View.GONE
                binding.sideChatContainer.removeView(chat)
                chat.setOnTouchListener(null)
                
                val isLandscapeNow = activity.resources.configuration.orientation == android.content.res.Configuration.ORIENTATION_LANDSCAPE
                val params = binding.videoContainer.layoutParams as ConstraintLayout.LayoutParams
                params.width = ConstraintLayout.LayoutParams.MATCH_PARENT
                
                if (isLandscapeNow || activity.isFullscreen) {
                    params.height = ConstraintLayout.LayoutParams.MATCH_PARENT
                    params.dimensionRatio = null
                } else {
                    params.height = 0
                    params.dimensionRatio = "H,16:9"
                    params.bottomToBottom = ConstraintLayout.LayoutParams.PARENT_ID
                    params.verticalBias = 0.0f
                }
                
                params.endToStart = ConstraintLayout.LayoutParams.UNSET
                params.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
                binding.videoContainer.layoutParams = params
                
                if (originalChatParent != null) {
                    val safeIndex = if (originalChatIndex in 0..originalChatParent!!.childCount) originalChatIndex else -1
                    originalChatParent?.addView(chat, safeIndex, originalChatParams)
                }
                
                // If still in landscape fullscreen, keep hidden
                if (activity.isFullscreen && !isTheatreMode) {
                    chat.visibility = View.GONE
                } else {
                    chat.setBackgroundColor(android.graphics.Color.parseColor("#0f0f0f"))
                    chat.visibility = View.VISIBLE
                }
                
                if (isActionBarReparentedToSide) {
                    val actionBar = binding.actionBar
                    binding.sideChatContainer.removeView(actionBar)
                    if (originalActionBarParent != null) {
                        val safeIndex = if (originalActionBarIndex in 0..originalActionBarParent!!.childCount) originalActionBarIndex else -1
                        originalActionBarParent?.addView(actionBar, safeIndex, originalActionBarParams)
                    }
                    isActionBarReparentedToSide = false
                }
                
                val isPortrait = activity.resources.configuration.orientation == android.content.res.Configuration.ORIENTATION_PORTRAIT
                if (isTablet && isPortrait && !isTheatreMode) {
                    binding.infoPanel.visibility = View.VISIBLE
                }

                isSideChatVisible = false
                originalChatParent = null
                originalActionBarParent = null
            }
        })
        
        animator.start()
    }
    fun onEnterPipMode() {
        val currentParams = binding.videoContainer.layoutParams as ConstraintLayout.LayoutParams
        savedVideoParams = ConstraintLayout.LayoutParams(currentParams)
        savedResizeMode = binding.playerView.resizeMode

        binding.videoOverlay.visibility = View.GONE
        binding.playPauseOverlay.visibility = View.GONE
        binding.actionBar.visibility = View.GONE
        binding.infoPanel.visibility = View.GONE

        if (isTheatreMode) {
             theatreTopBar?.visibility = View.GONE
             binding.theatreBackground.visibility = View.GONE
             binding.chatContainer.visibility = View.GONE
             binding.theatreBottomGradient.visibility = View.GONE
             
             binding.emoteComboContainer.visibility = View.GONE
             binding.floatingEmoteContainer.visibility = View.GONE
             binding.pinnedGiftsBlur.visibility = View.GONE
             binding.pinnedMessageContainer.visibility = View.GONE
             binding.pollContainer.visibility = View.GONE
             binding.predictionContainer.visibility = View.GONE
        }

        // PiP window: FIT and fill parent.
        binding.playerView.resizeMode = com.amazonaws.ivs.player.ResizeMode.FIT
        
        val params = binding.videoContainer.layoutParams as ConstraintLayout.LayoutParams
        params.width = ConstraintLayout.LayoutParams.MATCH_PARENT
        params.height = ConstraintLayout.LayoutParams.MATCH_PARENT
        
        params.dimensionRatio = null 
        params.matchConstraintPercentWidth = 1f
        params.matchConstraintPercentHeight = 1f
        params.matchConstraintDefaultWidth = ConstraintLayout.LayoutParams.MATCH_CONSTRAINT_SPREAD
        params.matchConstraintDefaultHeight = ConstraintLayout.LayoutParams.MATCH_CONSTRAINT_SPREAD
        
        params.topMargin = 0
        params.bottomMargin = 0
        params.topToTop = ConstraintLayout.LayoutParams.PARENT_ID
        params.bottomToBottom = ConstraintLayout.LayoutParams.PARENT_ID
        params.startToStart = ConstraintLayout.LayoutParams.PARENT_ID
        params.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
        
        params.verticalBias = 0.5f 
        params.horizontalBias = 0.5f
        
        binding.videoContainer.layoutParams = params
    }

    fun onExitPipMode() {
        val isTablet = activity.resources.getBoolean(R.bool.is_tablet)
        val isPortrait = activity.resources.configuration.orientation == android.content.res.Configuration.ORIENTATION_PORTRAIT
        if (isTablet && isSideChatVisible) {
            binding.actionBar.visibility = View.VISIBLE
        }
        if (isTablet && isPortrait && !isTheatreMode) {
            binding.infoPanel.visibility = View.VISIBLE
        }
        
        if (isTheatreMode) {
             theatreTopBar?.visibility = View.VISIBLE
             binding.theatreBackground.visibility = View.VISIBLE
             binding.chatContainer.visibility = View.VISIBLE
             binding.theatreBottomGradient.visibility = View.VISIBLE
             
             binding.emoteComboContainer.visibility = View.VISIBLE
             binding.floatingEmoteContainer.visibility = View.VISIBLE
             
             activity.overlayManager.updatePinnedGiftsUI()
             
             if (activity.chatStateManager.isPinnedMessageActive) {
                 binding.pinnedMessageContainer.visibility = View.VISIBLE
             }
             if (activity.chatStateManager.currentPoll != null) {
                 binding.pollContainer.visibility = View.VISIBLE
             }
             if (activity.chatStateManager.currentPrediction != null) {
                 binding.predictionContainer.visibility = View.VISIBLE
             }
        }
        
        savedResizeMode?.let {
            binding.playerView.resizeMode = it
        }
        savedVideoParams?.let {
            binding.videoContainer.layoutParams = it
        }
        
        savedVideoParams = null
        savedResizeMode = null
    }
    
    private fun getNavigationBarHeight(): Int {
        return if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.R) {
            val windowMetrics = activity.windowManager.currentWindowMetrics
            val insets = windowMetrics.windowInsets.getInsetsIgnoringVisibility(
                android.view.WindowInsets.Type.navigationBars()
            )
            insets.bottom
        } else {
            val resourceId = activity.resources.getIdentifier("navigation_bar_height", "dimen", "android")
            if (resourceId > 0) {
                activity.resources.getDimensionPixelSize(resourceId)
            } else {
                0
            }
        }
    }
    
    private var theatreKeyboardListener: android.view.ViewTreeObserver.OnGlobalLayoutListener? = null
    
    /** Disabled: the Activity's WindowInsetsListener handles the keyboard; chat input stays above video via elevation 2000f. */
    private fun setupTheatreModeKeyboardListener() {
        theatreKeyboardListener = null
    }
    
    private fun removeTheatreModeKeyboardListener() {
        theatreKeyboardListener?.let {
            binding.root.viewTreeObserver.removeOnGlobalLayoutListener(it)
        }
        theatreKeyboardListener = null
    }

    /** Phones in landscape: with the video overlay visible, the side chat shrinks and the action bar shows above it. */
    fun updateSideChatOverlayState(isOverlayVisible: Boolean) {
        if (!isSideChatVisible) return
        val isTablet = activity.resources.getBoolean(R.bool.is_tablet)
        if (isTablet) return 
        
        // Landscape only; in portrait the ActionBar isn't in the side container.
        val isPortrait = activity.resources.configuration.orientation == android.content.res.Configuration.ORIENTATION_PORTRAIT
        if (isPortrait) return
        
        val chat = binding.chatContainer
        if (chat.parent != binding.sideChatContainer) return
        
        // Force reset padding to avoid gaps from other animations
        chat.setPadding(chat.paddingLeft, 0, chat.paddingRight, chat.paddingBottom)
        
        val actionBar = binding.actionBar
        
        if (isOverlayVisible) {
            if (actionBar.parent != binding.sideChatContainer) {
                (actionBar.parent as? android.view.ViewGroup)?.removeView(actionBar)
                binding.sideChatContainer.addView(actionBar, 0)
                isActionBarReparentedToSide = true
            }
            
            actionBar.visibility = View.VISIBLE
            
            val actionParams = android.widget.LinearLayout.LayoutParams(
                android.widget.LinearLayout.LayoutParams.MATCH_PARENT, 
                android.widget.LinearLayout.LayoutParams.WRAP_CONTENT
            )
            actionParams.weight = 0f
            actionParams.setMargins(0, 0, 0, 0)
            actionBar.layoutParams = actionParams
            
            actionBar.setPadding(0, 0, 0, 0)
            
            val chatParams = chat.layoutParams as android.widget.LinearLayout.LayoutParams
            chatParams.width = android.widget.LinearLayout.LayoutParams.MATCH_PARENT
            chatParams.height = 0
            chatParams.weight = 1f
            chatParams.setMargins(0, 0, 0, 0)
            
            chat.setPadding(chat.paddingLeft, 0, chat.paddingRight, chat.paddingBottom)
            
            chat.layoutParams = chatParams
            
        } else {
            actionBar.visibility = View.GONE
            
            val chatParams = chat.layoutParams as android.widget.LinearLayout.LayoutParams
            chatParams.width = android.widget.LinearLayout.LayoutParams.MATCH_PARENT
            chatParams.height = android.widget.LinearLayout.LayoutParams.MATCH_PARENT
            chatParams.weight = 0f
            chatParams.setMargins(0, 0, 0, 0)
            chat.layoutParams = chatParams
        }
    }
}
