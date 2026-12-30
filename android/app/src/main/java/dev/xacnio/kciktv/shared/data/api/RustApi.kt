package dev.xacnio.kciktv.shared.data.api

import com.google.gson.Gson
import com.google.gson.reflect.TypeToken
import okhttp3.Headers
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Protocol
import okhttp3.RequestBody
import okhttp3.ResponseBody
import okhttp3.ResponseBody.Companion.toResponseBody
import okio.Buffer
import retrofit2.Response
import uniffi.kciktv_core.Endpoint
import uniffi.kciktv_core.HttpReply
import uniffi.kciktv_core.KickException
import java.io.IOException
import java.lang.reflect.Type

object RustApi {
    val gson: Gson = Gson()

    private val JSON = "application/json; charset=utf-8".toMediaType()

    /** Sends [endpoint] through the core. Network failures surface as IOException, like Retrofit. */
    suspend fun reply(endpoint: Endpoint): HttpReply {
        val started = android.os.SystemClock.elapsedRealtime()
        try {
            return uniffi.kciktv_mobile.send(endpoint)
        } catch (e: KickException.Timeout) {
            throw java.net.SocketTimeoutException("timeout").apply { initCause(e) }
        } catch (e: KickException) {
            throw IOException(describe(e), e)
        } finally {
            // Slow requests by kind only (the endpoint itself may hold a token).
            val took = android.os.SystemClock.elapsedRealtime() - started
            if (took > 1500) android.util.Log.w("RustApi", "slow ${endpoint.javaClass.simpleName}: ${took}ms")
        }
    }

    /** The body decoded as [T] on success; the raw body as errorBody otherwise. */
    suspend inline fun <reified T> call(endpoint: Endpoint): Response<T> =
        call(endpoint, object : TypeToken<T>() {}.type)

    suspend fun <T> call(endpoint: Endpoint, type: Type): Response<T> {
        val reply = reply(endpoint)
        val raw = rawResponse(reply, endpoint)
        if (!raw.isSuccessful) return Response.error(reply.body.toResponseBody(JSON), raw)
        val body: T? = if (reply.body.isBlank()) null else gson.fromJson<T>(reply.body, type)
        return Response.success(body, raw)
    }

    /** For endpoints whose callers read the body themselves (Response<ResponseBody>). */
    suspend fun callRaw(endpoint: Endpoint): Response<ResponseBody> {
        val reply = reply(endpoint)
        val raw = rawResponse(reply, endpoint)
        val body = reply.body.toResponseBody(contentType(reply))
        return if (raw.isSuccessful) Response.success(body, raw) else Response.error(body, raw)
    }

    /** For endpoints with no body worth reading (Response<Void>). */
    suspend fun callUnit(endpoint: Endpoint): Response<Void> {
        val reply = reply(endpoint)
        val raw = rawResponse(reply, endpoint)
        return if (raw.isSuccessful) Response.success(null, raw)
        else Response.error(reply.body.toResponseBody(JSON), raw)
    }

    /** An okhttp RequestBody (always JSON in this app) as the string the core sends. */
    fun bodyString(body: RequestBody): String {
        val buffer = Buffer()
        body.writeTo(buffer)
        return buffer.readUtf8()
    }

    fun toJson(value: Any?): String = gson.toJson(value)

    private fun contentType(reply: HttpReply) =
        reply.headers.firstOrNull { it.name.equals("content-type", ignoreCase = true) }
            ?.value?.let { runCatching { it.toMediaType() }.getOrNull() } ?: JSON

    private fun rawResponse(reply: HttpReply, endpoint: Endpoint): okhttp3.Response {
        val headers = Headers.Builder().apply {
            for (h in reply.headers) runCatching { addUnsafeNonAscii(h.name, h.value) }
        }.build()
        val code = reply.status.toInt()
        return okhttp3.Response.Builder()
            .code(code)
            .message(if (code in 200..299) "OK" else "HTTP $code")
            .protocol(Protocol.HTTP_1_1)
            .headers(headers)
            // Only for logging and Response.raw().request.url: the core already sent it.
            .request(okhttp3.Request.Builder().url("https://kick.com/#${endpoint.javaClass.simpleName}").build())
            .build()
    }

    fun describe(e: KickException): String = when (e) {
        is KickException.Network -> e.v1
        is KickException.Timeout -> "timeout"
        is KickException.Status -> "HTTP ${e.status}"
        is KickException.Decode -> "decode: ${e.v1}"
        is KickException.Config -> "config: ${e.v1}"
        is KickException.Other -> e.v1
    }
}
