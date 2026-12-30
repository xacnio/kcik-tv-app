package dev.xacnio.kciktv.mobile.ui.player

import android.util.Log
import dev.xacnio.kciktv.R
import top.canyie.pine.Pine
import top.canyie.pine.PineConfig
import top.canyie.pine.callback.MethodHook
import java.lang.reflect.Field
import java.nio.ByteBuffer

/** Runs RNNoise in place on IVS's decoded PCM by hooking AudioTrackRenderer.render() with Pine.
 *  Depends on undocumented IVS internals and ART inline hooking; IVS SDK or Android updates can break it. */
object AudioNrTap {
    private const val TAG = "AudioNrTap"

    @Volatile private var installed = false
    @Volatile private var dbgCount = 0L

    /** Noise-reduction preset: [baseWet] is the denoise mix, [vadAdapt] lowers it during speech via RNNoise's VAD. */
    data class NrPreset(val nameRes: Int, val baseWet: Float, val vadAdapt: Float)

    /** Index 0 must be "Off". Order defines the dropdown and the stored pref index. */
    val PRESETS = listOf(
        NrPreset(R.string.nr_off, 0.0f, 0.0f),
        NrPreset(R.string.nr_light, 0.55f, 0.0f),
        NrPreset(R.string.nr_balanced, 0.72f, 0.0f),
        NrPreset(R.string.nr_strong, 0.90f, 0.0f),
        NrPreset(R.string.nr_voice, 0.90f, 0.45f),
        NrPreset(R.string.nr_max, 0.96f, 0.0f)
    )

    @Volatile var level = 0
    @Volatile private var baseWet = 0.0f
    @Volatile private var vadAdapt = 0.0f

    fun setPreset(index: Int) {
        val i = index.coerceIn(0, PRESETS.size - 1)
        level = i
        baseWet = PRESETS[i].baseWet
        vadAdapt = PRESETS[i].vadAdapt
    }

    private var nativeLoaded = false
    @Volatile private var handle: Long = 0L
    @Volatile private var nonDirectWarned = false

    private external fun nrCreate(channels: Int): Long
    private external fun nrDestroy(handle: Long)
    private external fun nrProcess(handle: Long, buf: ByteBuffer, startByte: Int, sizeBytes: Int, baseWet: Float, vadAdapt: Float)

    init {
        nativeLoaded = try {
            System.loadLibrary("rnnoise_nr"); true
        } catch (t: Throwable) {
            Log.e(TAG, "loadLibrary(rnnoise_nr) failed", t); false
        }
    }

    private fun findField(obj: Any, predicate: (Field) -> Boolean): Field? {
        var c: Class<*>? = obj.javaClass
        while (c != null && c != Any::class.java) {
            c.declaredFields.firstOrNull(predicate)?.let { it.isAccessible = true; return it }
            c = c.superclass
        }
        return null
    }

    private fun fieldByType(obj: Any, typeSuffix: String): Any? =
        findField(obj) { it.type.name.endsWith(typeSuffix) }?.get(obj)

    private fun fieldByName(obj: Any, name: String): Any? =
        findField(obj) { it.name == name }?.get(obj)

    /** Creates the native RNNoise context for the live AudioTrack's channel count (once). */
    @Volatile private var formatLogged = false
    fun logFormat(player: Any) {
        if (formatLogged || !nativeLoaded) return
        try {
            val platform = fieldByType(player, ".Platform") ?: run { Log.w(TAG, "logFormat: no Platform"); return }
            val audioRenderer = fieldByName(platform, "audioRenderer") ?: run { Log.w(TAG, "logFormat: audioRenderer=null"); return }
            val track = fieldByName(audioRenderer, "track") ?: run { Log.w(TAG, "logFormat: AudioTrack not created yet"); return }
            val at = track as android.media.AudioTrack
            Log.i(TAG, "🎧 PCM FORMAT: sampleRate=${at.sampleRate}Hz channels=${at.channelCount} encoding=${at.audioFormat}")
            if (at.sampleRate != 48000) {
                Log.w(TAG, "⚠ sampleRate=${at.sampleRate} (RNNoise expects 48000) — quality may degrade")
            }
            if (handle == 0L) {
                handle = nrCreate(at.channelCount)
                Log.i(TAG, "RNNoise context created handle=$handle channels=${at.channelCount}")
            }
            formatLogged = true
        } catch (t: Throwable) {
            Log.e(TAG, "logFormat failed", t)
        }
    }

    /** Installs the render() hook once. Safe to call repeatedly. */
    fun install() {
        if (installed || !nativeLoaded) return
        synchronized(this) {
            if (installed) return
            try {
                PineConfig.debug = false
                PineConfig.debuggable = true

                val cls = Class.forName("com.amazonaws.ivs.player.AudioTrackRenderer")
                val render = cls.getDeclaredMethod(
                    "render",
                    ByteBuffer::class.java,
                    Int::class.javaPrimitiveType,
                    Long::class.javaPrimitiveType
                )

                Pine.hook(render, object : MethodHook() {
                    override fun beforeCall(frame: Pine.CallFrame) {
                        try {
                            val h = handle
                            val buf = frame.args[0] as? ByteBuffer ?: return
                            val size = frame.args[1] as? Int ?: return
                            if (dbgCount++ == 0L) {
                                Log.i(TAG, "beforeCall: handle=$h level=$level baseWet=$baseWet size=$size direct=${buf.isDirect} ro=${buf.isReadOnly} pos=${buf.position()} cap=${buf.capacity()}")
                            }
                            if (h == 0L || level <= 0 || size <= 0) return
                            // Write via the direct native address (bypasses the Java read-only flag,
                            // which MediaCodec output buffers set even though the memory is writable).
                            if (!buf.isDirect) {
                                if (!nonDirectWarned) { Log.w(TAG, "render buffer not direct — passthrough"); nonDirectWarned = true }
                                return
                            }
                            nrProcess(h, buf, buf.position(), size, baseWet, vadAdapt)
                        } catch (t: Throwable) {
                            Log.e(TAG, "beforeCall error", t)
                        }
                    }
                })

                installed = true
                Log.i(TAG, "✅ RNNoise hook installed on AudioTrackRenderer.render()")
            } catch (t: Throwable) {
                Log.e(TAG, "❌ Hook install FAILED: ${t.javaClass.simpleName}: ${t.message}", t)
            }
        }
    }
}
