package dev.xacnio.kciktv.shared.messenger

import android.app.BroadcastOptions
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Binder
import android.os.Build
import android.os.IBinder
import android.util.Log
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import java.util.UUID

/** UnifiedPush (spec AND_3) by hand: the connector library needs a newer Kotlin. A push only means "wake up";
 *  events without the registration's token are ignored. */
object SecurePush {

    private const val TAG = "SecurePush"
    private const val REGISTER = "org.unifiedpush.android.distributor.REGISTER"
    private const val UNREGISTER = "org.unifiedpush.android.distributor.UNREGISTER"
    private const val MESSAGE_ACK = "org.unifiedpush.android.distributor.MESSAGE_ACK"
    internal const val NEW_ENDPOINT = "org.unifiedpush.android.connector.NEW_ENDPOINT"
    internal const val MESSAGE = "org.unifiedpush.android.connector.MESSAGE"
    internal const val UNREGISTERED = "org.unifiedpush.android.connector.UNREGISTERED"
    internal const val REGISTRATION_FAILED = "org.unifiedpush.android.connector.REGISTRATION_FAILED"
    internal const val TEMP_UNAVAILABLE = "org.unifiedpush.android.connector.TEMP_UNAVAILABLE"

    /** Push apps installed (package names). */
    fun distributors(context: Context): List<String> = runCatching {
        val pm = context.packageManager
        @Suppress("DEPRECATION")
        pm.queryBroadcastReceivers(Intent(REGISTER), 0)
            .mapNotNull { it.activityInfo?.packageName }
            .filter { it != context.packageName }
            .distinct()
    }.getOrDefault(emptyList())

    /** The push app registered with (none: instant push is off). */
    fun distributor(context: Context): String? = AppPreferences(context).securePushDistributor

    /** A push app's name as the launcher shows it. */
    fun label(context: Context, pkg: String): String = runCatching {
        val pm = context.packageManager
        pm.getApplicationLabel(pm.getApplicationInfo(pkg, 0)).toString()
    }.getOrDefault(pkg)

    /** Registers with [pkg] (again, with the same token: the push app answers with the endpoint). */
    fun register(context: Context, pkg: String) {
        val p = AppPreferences(context)
        if (p.securePushDistributor != pkg) {
            // Another push app: the old one lets go, a new token for the new one.
            p.securePushDistributor?.let { old -> send(context, old, UNREGISTER, p.securePushToken) }
            p.securePushToken = null
        }
        val token = p.securePushToken ?: UUID.randomUUID().toString().also { p.securePushToken = it }
        p.securePushDistributor = pkg
        send(context, pkg, REGISTER, token) {
            putExtra("application", context.packageName)
            putExtra("message", "KCIKTV")
        }
    }

    /** Registered before: again (the push app may have moved the endpoint, or forgotten us). */
    fun reRegister(context: Context) {
        val pkg = distributor(context) ?: return
        if (pkg !in distributors(context)) {
            // The push app was uninstalled.
            forget(context)
            return
        }
        register(context, pkg)
    }

    fun unregister(context: Context) {
        val p = AppPreferences(context)
        val pkg = p.securePushDistributor
        if (pkg != null) send(context, pkg, UNREGISTER, p.securePushToken)
        forget(context)
    }

    private fun forget(context: Context) {
        val p = AppPreferences(context)
        p.securePushDistributor = null
        p.securePushToken = null
    }

    internal fun tokenOk(context: Context, token: String?): Boolean {
        val mine = AppPreferences(context).securePushToken
        return mine != null && token != null && token == mine
    }

    internal fun ack(context: Context, token: String, id: String?) {
        if (id.isNullOrEmpty()) return
        val pkg = distributor(context) ?: return
        send(context, pkg, MESSAGE_ACK, token) { putExtra("id", id) }
    }

    /** A request to the push app, showing who sends it (an immutable PendingIntent; Android 14+: the shared identity). */
    private fun send(context: Context, pkg: String, action: String, token: String?, extra: Intent.() -> Unit = {}) {
        if (token == null) return
        runCatching {
            val pi = PendingIntent.getBroadcast(
                context, 0, Intent("org.unifiedpush.dummy_app").setPackage("org.unifiedpush.dummy_app"), PendingIntent.FLAG_IMMUTABLE
            )
            val intent = Intent(action).setPackage(pkg).putExtra("token", token).putExtra("pi", pi).apply(extra)
            if (Build.VERSION.SDK_INT >= 34) {
                context.sendBroadcast(intent, null, BroadcastOptions.makeBasic().setShareIdentityEnabled(true).toBundle())
            } else {
                context.sendBroadcast(intent)
            }
        }.onFailure { Log.w(TAG, "push request failed: ${it.javaClass.simpleName}") }
    }
}

/** Events from the push app. Only ones carrying our token count. */
class SecurePushReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val ctx = context.applicationContext
        val token = intent.getStringExtra("token")
        if (!SecurePush.tokenOk(ctx, token)) return
        when (intent.action) {
            SecurePush.NEW_ENDPOINT -> {
                val url = intent.getStringExtra("endpoint")
                SecurePush.ack(ctx, token!!, intent.getStringExtra("id"))
                if (url != null && url.length <= 1000) SecureMessaging.onPushEndpoint(ctx, url)
            }
            SecurePush.MESSAGE -> {
                SecurePush.ack(ctx, token!!, intent.getStringExtra("id"))
                // "Wake up": the messages themselves come from the relays.
                SecureMessaging.onPushWake(ctx)
            }
            SecurePush.REGISTRATION_FAILED -> SecureMessaging.onPushFailed(ctx, intent.getStringExtra("reason") ?: "INTERNAL_ERROR")
            SecurePush.UNREGISTERED -> {
                AppPreferences(ctx).apply { securePushDistributor = null; securePushToken = null }
                SecureMessaging.onPushEndpoint(ctx, null)
            }
            SecurePush.TEMP_UNAVAILABLE -> {}
        }
    }
}

/** Held by the push app for a few seconds around a push, so the wake's work may start. */
class SecurePushRaiseService : Service() {
    private val binder = Binder()
    override fun onBind(intent: Intent?): IBinder = binder
}
