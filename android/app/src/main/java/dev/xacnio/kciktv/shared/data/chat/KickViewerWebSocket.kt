package dev.xacnio.kciktv.shared.data.chat

import android.os.Handler
import android.os.Looper
import android.util.Log
import dev.xacnio.kciktv.shared.data.mock.MockConfig
import okhttp3.OkHttpClient
import uniffi.kciktv_mobile.ViewerSocket
import uniffi.kciktv_mobile.ViewerSocketListener
import java.lang.ref.WeakReference

/** Viewer presence socket run by the Rust core; state and listener callbacks come on the socket thread, [onTokenRequest] on main. */
class KickViewerWebSocket(@Suppress("UNUSED_PARAMETER") client: OkHttpClient) {
    private val TAG = "KickViewerWS"
    private val handler = Handler(Looper.getMainLooper())

    // The listener holds this weakly; once unreachable the Rust object is freed, closing the socket.
    private val socket = ViewerSocket(Listener(WeakReference(this)))

    // (isConnected, isFirstConnection)
    @Volatile var onConnectionStateChanged: ((Boolean, Boolean) -> Unit)? = null

    // Called before each reconnect to get a fresh token.
    @Volatile var onTokenRequest: ((channelId: String, livestreamId: String?, callback: (String?) -> Unit) -> Unit)? = null

    interface ViewerWebSocketListener {
        fun onEvent(event: String, data: String)
    }

    @Volatile private var listener: ViewerWebSocketListener? = null

    fun setListener(listener: ViewerWebSocketListener) {
        this.listener = listener
    }

    private class Listener(private val owner: WeakReference<KickViewerWebSocket>) : ViewerSocketListener {
        override fun onConnectionState(connected: Boolean, firstConnection: Boolean) {
            owner.get()?.onConnectionStateChanged?.invoke(connected, firstConnection)
        }

        override fun onEvent(event: String, data: String) {
            owner.get()?.listener?.onEvent(event, data)
        }

        override fun onTokenRequest(requestId: ULong, channelId: String, livestreamId: String?): Boolean {
            val o = owner.get() ?: return false
            val request = o.onTokenRequest ?: return false
            o.handler.post {
                request(channelId, livestreamId) { newToken -> o.socket.provideToken(requestId, newToken) }
            }
            return true
        }
    }

    fun connect(token: String, channelId: String, livestreamId: String?) {
        // Mock mode has no viewer server.
        if (MockConfig.enabled) {
            Log.d(TAG, "Mock mode: viewer WS not connected")
            return
        }
        socket.connect(token, channelId, livestreamId)
    }

    /** Intentional; disables auto-reconnect. */
    fun disconnect() {
        socket.disconnect()
    }
}
