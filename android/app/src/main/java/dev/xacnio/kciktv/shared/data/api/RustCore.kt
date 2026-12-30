package dev.xacnio.kciktv.shared.data.api

import com.google.gson.reflect.TypeToken
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Protocol
import okhttp3.ResponseBody.Companion.toResponseBody
import retrofit2.Response
import uniffi.kciktv_core.KickException
import java.io.IOException
import java.lang.reflect.Type

object RustCore {

    /** The session's token for the core's calls that need one (signing in and out sets it). */
    fun setToken(token: String?) {
        runCatching { uniffi.kciktv_mobile.setApiToken(token?.takeIf { it.isNotBlank() }) }
    }

    /** Runs the core's [method]; [token] overrides the session's. Failures surface as IOException, like Retrofit's. */
    suspend inline fun <reified T> call(method: String, args: Map<String, Any?> = emptyMap(), token: String? = null): T =
        call(method, args, token, object : TypeToken<T>() {}.type)

    suspend fun <T> call(method: String, args: Map<String, Any?>, token: String?, type: Type): T {
        if (token != null) setToken(token)
        val started = android.os.SystemClock.elapsedRealtime()
        val json = try {
            uniffi.kciktv_mobile.call(method, RustApi.gson.toJson(args.filterValues { it != null }))
        } catch (e: KickException.Timeout) {
            throw java.net.SocketTimeoutException("timeout").apply { initCause(e) }
        } catch (e: KickException) {
            throw IOException("$method: ${e.message}", e)
        } finally {
            val took = android.os.SystemClock.elapsedRealtime() - started
            if (took > 1500) android.util.Log.w("RustApi", "slow $method: ${took}ms")
        }
        return RustApi.gson.fromJson(json, type)
    }

    /** [call] as a Response: Kick's error statuses become error responses; network failures still throw. */
    suspend inline fun <reified T> respond(method: String, args: Map<String, Any?> = emptyMap(), token: String? = null): Response<T> =
        respond(method, args, token, object : TypeToken<T>() {}.type)

    suspend fun <T> respond(method: String, args: Map<String, Any?>, token: String?, type: Type): Response<T> =
        try {
            Response.success(call<T>(method, args, token, type), raw(method, 200))
        } catch (e: IOException) {
            val status = (e.cause as? KickException.Status) ?: throw e
            val code = status.status.toInt().takeIf { it >= 400 } ?: 500
            Response.error(status.body.toResponseBody(JSON), raw(method, code))
        }

    private val JSON = "application/json; charset=utf-8".toMediaType()

    private fun raw(method: String, code: Int): okhttp3.Response =
        okhttp3.Response.Builder()
            .code(code)
            .message(if (code in 200..299) "OK" else "HTTP $code")
            .protocol(Protocol.HTTP_1_1)
            // Only for logging: the core made the requests.
            .request(okhttp3.Request.Builder().url("https://kick.com/#core.$method").build())
            .build()
}
