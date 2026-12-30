package dev.xacnio.kciktv.mobile.ui.state

import android.view.View
import dev.xacnio.kciktv.mobile.MobilePlayerActivity

class LoadingStateManager(private val activity: MobilePlayerActivity) {

    private val binding get() = activity.binding

    fun showError(message: String) {
        hideLoading()
        activity.isErrorStateActive = true
        binding.errorText.text = message
        activity.showOverlay()
    }

    fun showLoading() {
        activity.playerManager.startBufferingSpinner()
        binding.loadingOverlay.visibility = View.VISIBLE
    }

    fun hideLoading() {
        activity.playerManager.stopBufferingSpinner()
        binding.loadingOverlay.visibility = View.GONE
    }
}
