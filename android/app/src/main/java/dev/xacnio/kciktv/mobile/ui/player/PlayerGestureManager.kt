package dev.xacnio.kciktv.mobile.ui.player

import android.annotation.SuppressLint
import android.view.GestureDetector
import android.view.MotionEvent
import android.view.View
import dev.xacnio.kciktv.mobile.MobilePlayerActivity

class PlayerGestureManager(private val activity: MobilePlayerActivity) {

    lateinit var playerGestureDetector: GestureDetector

    @SuppressLint("ClickableViewAccessibility")
    fun setupPlayerGestureDetector() {
        playerGestureDetector = GestureDetector(activity, object : GestureDetector.SimpleOnGestureListener() {
            override fun onDown(e: MotionEvent): Boolean {
                return true
            }

            override fun onSingleTapConfirmed(e: MotionEvent): Boolean {
                // Ignore taps if an overlay was just hidden (e.g. closing pinned message)
                if (System.currentTimeMillis() - activity.overlayManager.lastOverlayHideTime < 500) {
                    return false
                }

                fun isTapOnView(view: View): Boolean {
                    if (view.visibility != View.VISIBLE) return false
                    val location = IntArray(2)
                    view.getLocationOnScreen(location)
                    val x = e.rawX
                    val y = e.rawY
                    return x >= location[0] && x <= location[0] + view.width &&
                           y >= location[1] && y <= location[1] + view.height
                }
                
                // Check if tap is on overlay elements (pinned message, prediction, poll, pinned gifts)
                if (isTapOnView(activity.binding.chatOverlayContainer) ||
                    isTapOnView(activity.binding.predictionContainer) ||
                    isTapOnView(activity.binding.pinnedGiftsBlur)) {
                    return false
                }
                
                if (activity.binding.playPauseOverlay.visibility == View.VISIBLE || activity.binding.videoOverlay.visibility == View.VISIBLE) {
                    activity.hideOverlay()
                    activity.stopProgressUpdater()
                } else {
                    activity.showOverlay()
                    activity.startProgressUpdater()
                }
                return true
            }
            
            override fun onDoubleTap(e: MotionEvent): Boolean {
                 // Double tap rewind disabled
                 return super.onDoubleTap(e)
            }

            override fun onLongPress(e: MotionEvent) {
                 try {
                     if (activity.fullscreenToggleManager.isTheatreMode) {
                         activity.fullscreenToggleManager.toggleTheatreFitMode()
                     }
                 } catch (e: Exception) {
                 }
            }
            
            override fun onScroll(e1: MotionEvent?, e2: MotionEvent, distanceX: Float, distanceY: Float): Boolean {
                if (e1 == null) return false
                
                val deltaX = e2.rawX - e1.rawX
                val deltaY = e2.rawY - e1.rawY
                
                val isLandscapeConfig = activity.resources.configuration.orientation == android.content.res.Configuration.ORIENTATION_LANDSCAPE
                val isFullscreen = activity.isFullscreen
                val isSideChatVisible = activity.fullscreenToggleManager.isSideChatVisible
                
                // Use root width for accurate dimensions in split-screen/landscape
                var screenWidth = activity.binding.root.width
                var screenHeight = activity.binding.root.height
                if (screenWidth == 0) screenWidth = activity.resources.displayMetrics.widthPixels
                if (screenHeight == 0) {
                    screenHeight = activity.resources.displayMetrics.heightPixels
                }
                
                val isVisualLandscape = screenWidth > screenHeight
                val effectiveLandscape = isLandscapeConfig || isFullscreen || isVisualLandscape
                
                val edgeMargin = 24 * activity.resources.displayMetrics.density
                
                if (effectiveLandscape) {
                     android.util.Log.d("PlayerGesture", "onScroll: deltaX=$deltaX, deltaY=$deltaY, isSideChatVisible=$isSideChatVisible, effectiveLandscape=true (conf=$isLandscapeConfig, full=$isFullscreen, vis=$isVisualLandscape)")
                }

                // In landscape, prioritize horizontal swipes for chat (split-view)
                if (effectiveLandscape) {
                    if (kotlin.math.abs(deltaX) > kotlin.math.abs(deltaY) * 1.1) {
                        if (deltaX < -20 && !isSideChatVisible) {
                            android.util.Log.d("PlayerGesture", "onScroll: Open Chat Triggered")
                            activity.fullscreenToggleManager.showSideChat()
                            return true
                        }
                        if (deltaX > 20 && isSideChatVisible) {
                            android.util.Log.d("PlayerGesture", "onScroll: Hide Chat Triggered")
                            activity.fullscreenToggleManager.hideSideChat()
                            return true
                        }
                        // Consume horizontal moves anyway to block overlay tap
                        return true
                    } else if (kotlin.math.abs(deltaY) > kotlin.math.abs(deltaX) * 1.1) {
                        if (deltaY > 50) {
                            // Ignore swipes from the top edge (notification shade).
                            if (e1.rawY < edgeMargin) {
                                return false
                            }

                            if (activity.fullscreenToggleManager.isTheatreMode) {
                                return true
                            }
                            
                            if (isFullscreen) {
                                 activity.fullscreenToggleManager.exitFullscreen()
                                 return true
                            }
                        }
                        
                        // Swipe Up -> Go Back (Close Player)
                        if (deltaY < -50 && !isFullscreen && !effectiveLandscape) {
                             activity.onBackPressedDispatcher.onBackPressed()
                             return true
                        }
                    }
                }
                return false
            }
            
            override fun onFling(e1: MotionEvent?, e2: MotionEvent, velocityX: Float, velocityY: Float): Boolean {
                 if (e1 == null) return false
                 
                 val deltaX = e2.rawX - e1.rawX
                 val deltaY = e2.rawY - e1.rawY
                 
                 val isLandscapeConfig = activity.resources.configuration.orientation == android.content.res.Configuration.ORIENTATION_LANDSCAPE
                 val isFullscreen = activity.isFullscreen
                 
                 var screenWidth = activity.binding.root.width
                 var screenHeight = activity.binding.root.height
                 if (screenWidth == 0) screenWidth = activity.resources.displayMetrics.widthPixels
                 if (screenHeight == 0) screenHeight = activity.resources.displayMetrics.heightPixels
                 
                 val isVisualLandscape = screenWidth > screenHeight
                 val effectiveLandscape = isLandscapeConfig || isFullscreen || isVisualLandscape
                 
                 if (effectiveLandscape) {
                     android.util.Log.d("PlayerGesture", "onFling: deltaX=$deltaX, deltaY=$deltaY, effectiveLandscape=true")
                 }

                if (effectiveLandscape) {
                     if (kotlin.math.abs(deltaX) > kotlin.math.abs(deltaY)) {
                         if (deltaX < -30 && !activity.fullscreenToggleManager.isSideChatVisible) {
                             android.util.Log.d("PlayerGesture", "onFling: Open Chat Triggered")
                             activity.fullscreenToggleManager.showSideChat()
                             return true
                         }
                         if (deltaX > 30 && activity.fullscreenToggleManager.isSideChatVisible) {
                             android.util.Log.d("PlayerGesture", "onFling: Hide Chat Triggered")
                             activity.fullscreenToggleManager.hideSideChat()
                             return true
                         }
                         return true
                     }
                 }

                 fun isOnOverlayElement(): Boolean {
                     fun checkView(view: View): Boolean {
                         if (view.visibility != View.VISIBLE) return false
                         val location = IntArray(2)
                         view.getLocationOnScreen(location)
                         val x = e1.rawX
                         val y = e1.rawY
                         return x >= location[0] && x <= location[0] + view.width &&
                                y >= location[1] && y <= location[1] + view.height
                     }
                     return checkView(activity.binding.chatOverlayContainer) ||
                            checkView(activity.binding.predictionContainer) ||
                            checkView(activity.binding.pinnedGiftsBlur)
                 }
                 
                 // Skip flings that started on overlay elements (side chat is handled above).
                 if (isOnOverlayElement()) return false
                 
                 // Ignore swipes from the top edge (notification shade).
                 val topEdgeMargin = 24 * activity.resources.displayMetrics.density
                 if (e1.rawY < topEdgeMargin) {
                     return false
                 }
                 
                 if (kotlin.math.abs(deltaY) > kotlin.math.abs(deltaX) && deltaY > 150 && kotlin.math.abs(velocityY) > 100) {
                      if (activity.fullscreenToggleManager.isTheatreMode) {
                          return true
                      }

                      if (activity.isFullscreen) {
                          activity.fullscreenToggleManager.exitFullscreen()
                          return true
                      }
                      // Portrait swipe-down is handled by DragToMiniPlayerManager via touch events
                  }

                 // Swipe Up (portrait) → enter fullscreen
                 if (kotlin.math.abs(deltaY) > kotlin.math.abs(deltaX) && deltaY < -150 && kotlin.math.abs(velocityY) > 100) {
                     if (!effectiveLandscape && !activity.isFullscreen && !activity.fullscreenToggleManager.isTheatreMode) {
                         activity.fullscreenToggleManager.enterFullscreen()
                         return true
                     }
                 }

                 return false
            }

        })

        val touchListener = View.OnTouchListener { _, event ->
            val dragManager = activity.dragToMiniPlayerManager
            
            when (event.action) {
                MotionEvent.ACTION_DOWN -> {
                    dragManager.onTouchDown(event.rawX, event.rawY)
                    // Gesture detector needs every DOWN to track onDown.
                    playerGestureDetector.onTouchEvent(event)
                }
                MotionEvent.ACTION_MOVE -> {
                    if (dragManager.isDragToMiniActive) {
                        dragManager.onTouchMove(event.rawX, event.rawY)
                    } else {
                        val handled = dragManager.onTouchMove(event.rawX, event.rawY)
                        if (!handled) {
                            playerGestureDetector.onTouchEvent(event)
                        }
                    }
                }
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                    if (dragManager.isDragToMiniActive) {
                        dragManager.onTouchUp(event.rawY)
                    } else {
                        playerGestureDetector.onTouchEvent(event)
                        if (event.action == MotionEvent.ACTION_UP) {
                            if (activity.binding.videoOverlay.visibility == View.VISIBLE) {
                                activity.mainHandler.removeCallbacks(activity.getHideOverlayRunnable())
                                activity.mainHandler.postDelayed(activity.getHideOverlayRunnable(), 3000)
                            }
                        }
                    }
                }
                else -> {
                    playerGestureDetector.onTouchEvent(event)
                }
            }
            true
        }
        
        activity.binding.playerView.setOnTouchListener(touchListener)
        activity.binding.playPauseOverlay.setOnTouchListener(touchListener)
        activity.binding.videoOverlay.setOnTouchListener(touchListener)
        activity.binding.sideChatContainer.setOnTouchListener(touchListener)
        activity.binding.videoContainer.setOnTouchListener(touchListener)
        
        activity.binding.rewindButton.setOnClickListener {
            activity.handleRewindRequest()
        }
    }
}
