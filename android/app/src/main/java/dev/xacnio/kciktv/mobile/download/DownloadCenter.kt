package dev.xacnio.kciktv.mobile.download

import android.content.ContentValues
import android.content.Context
import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaMuxer
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.util.Log
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Semaphore
import okhttp3.OkHttpClient
import okhttp3.Request
import java.io.File
import java.io.OutputStream
import java.nio.ByteBuffer
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong

/** Saves a VOD or clip to Movies/KCIKTV in the background (HLS TS is remuxed to MP4, fMP4 concatenated, MP4 copied). */
object DownloadCenter {

    private const val TAG = "DownloadCenter"
    private const val WORKERS = 6
    /** Max segments fetched but not yet written (bounds memory). */
    private const val WINDOW = 12
    private const val FOLDER = "KCIKTV"

    enum class Kind { VOD, CLIP }
    enum class State { QUEUED, DOWNLOADING, CONVERTING, DONE, FAILED, CANCELLED }

    data class Item(
        val id: Long,
        val kind: Kind,
        val title: String,
        val channel: String,
        val thumbnail: String?,
        val source: String,
        val quality: String? = null,
        val state: State = State.QUEUED,
        /** 0..1 of the current phase. */
        val progress: Float = 0f,
        val bytes: Long = 0L,
        val speed: Long = 0L,
        val output: Uri? = null,
        val fileName: String? = null,
        val error: String? = null,
    ) {
        val active get() = state == State.QUEUED || state == State.DOWNLOADING || state == State.CONVERTING
    }

    /** One rendition of an HLS master playlist. */
    data class Variant(
        val label: String,
        val url: String,
        val bandwidth: Long,
        val averageBandwidth: Long = 0L,
        val width: Int = 0,
        val height: Int = 0,
    ) {
        val rate: Long get() = if (averageBandwidth > 0) averageBandwidth else bandwidth
    }

    private val _items = MutableStateFlow<List<Item>>(emptyList())
    val items: StateFlow<List<Item>> = _items.asStateFlow()

    val activeCount: Int get() = _items.value.count { it.active }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val jobs = ConcurrentHashMap<Long, Job>()
    /** Two downloads at a time; the rest queue. */
    private val slots = Semaphore(2)
    private val ids = AtomicLong(System.currentTimeMillis())

    private val http: OkHttpClient by lazy {
        OkHttpClient.Builder()
            .connectTimeout(15, TimeUnit.SECONDS)
            .readTimeout(30, TimeUnit.SECONDS)
            .retryOnConnectionFailure(true)
            .build()
    }

    private const val UA = "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Mobile Safari/537.36"

    /** Empty when the source is a single rendition or not HLS. Blocking. */
    fun variants(source: String): List<Variant> {
        if (!isHls(source)) return emptyList()
        val text = runCatching { fetchText(source) }.getOrNull() ?: return emptyList()
        return parseMaster(text, source)
    }

    /** Seconds; 0 when unknown. Blocking. */
    fun duration(variant: Variant): Double =
        runCatching { parseMedia(fetchText(variant.url), variant.url).duration }.getOrDefault(0.0)

    fun enqueue(
        context: Context,
        kind: Kind,
        title: String,
        channel: String,
        thumbnail: String?,
        source: String,
        variant: Variant? = null,
    ): Item {
        val item = Item(
            id = ids.incrementAndGet(),
            kind = kind,
            title = title.ifBlank { channel },
            channel = channel,
            thumbnail = thumbnail,
            source = variant?.url ?: source,
            quality = variant?.label,
        )
        add(item)
        val app = context.applicationContext
        DownloadService.start(app)
        jobs[item.id] = scope.launch {
            slots.acquire()
            try {
                run(app, item)
            } finally {
                slots.release()
                jobs.remove(item.id)
            }
        }
        return item
    }

    fun cancel(id: Long) {
        jobs.remove(id)?.cancel()
        update(id) { if (it.active) it.copy(state = State.CANCELLED, speed = 0) else it }
    }

    fun remove(id: Long) {
        if (_items.value.firstOrNull { it.id == id }?.active == true) return
        _items.value = _items.value.filterNot { it.id == id }
    }

    fun clearFinished() {
        _items.value = _items.value.filter { it.active }
    }

    private fun update(id: Long, f: (Item) -> Item) {
        synchronized(this) {
            val list = _items.value
            val i = list.indexOfFirst { it.id == id }
            if (i < 0) return
            _items.value = list.toMutableList().also { it[i] = f(list[i]) }
        }
    }

    private fun add(item: Item) {
        synchronized(this) { _items.value = listOf(item) + _items.value }
    }

    private suspend fun run(context: Context, start: Item) {
        val id = start.id
        var sink: Sink? = null
        var temp: File? = null
        try {
            update(id) { it.copy(state = State.DOWNLOADING, progress = 0f) }
            val base = safeName("${start.channel}_${start.title}").take(80) + "_" + (id % 100000)

            if (!isHls(start.source)) {
                val out = Sink.create(context, "$base.mp4", "video/mp4").also { sink = it }
                copyDirect(id, start.source, out.stream())
                done(context, id, out)
                return
            }

            var mediaUrl = start.source
            var text = fetchText(mediaUrl)
            if (text.contains("#EXT-X-STREAM-INF")) {
                val best = parseMaster(text, mediaUrl).firstOrNull() ?: throw IllegalStateException("no renditions")
                mediaUrl = best.url
                if (start.quality == null) update(id) { it.copy(quality = best.label) }
                text = fetchText(mediaUrl)
            }
            val playlist = parseMedia(text, mediaUrl)
            if (playlist.segments.isEmpty()) throw IllegalStateException("empty playlist")
            if (playlist.encrypted) throw IllegalStateException("encrypted stream")

            val fmp4 = playlist.init != null ||
                playlist.segments.first().substringBefore('?').let { it.endsWith(".m4s") || it.endsWith(".mp4") }

            if (fmp4) {
                // fMP4: init + fragments in order already form an MP4.
                val file = Sink.create(context, "$base.mp4", "video/mp4").also { sink = it }
                file.stream().use { out ->
                    playlist.init?.let { out.write(fetchBytes(it)) }
                    fetchSegments(id, playlist.segments, out)
                }
                done(context, id, file)
                return
            }

            // MPEG-TS: joined into one file, then remuxed into an MP4.
            val dir = File(context.externalCacheDir ?: context.cacheDir, "downloads").apply { mkdirs() }
            val joined = File(dir, "$id.ts").also { temp = it }
            joined.outputStream().buffered(1 shl 16).use { out -> fetchSegments(id, playlist.segments, out) }

            update(id) { it.copy(state = State.CONVERTING, progress = 0f, speed = 0) }
            val mp4 = Sink.create(context, "$base.mp4", "video/mp4").also { sink = it }
            val ok = try {
                remux(id, joined, mp4, playlist.duration)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Throwable) {
                Log.w(TAG, "remux failed: ${e.javaClass.simpleName}: ${e.message}")
                false
            }
            if (ok) {
                done(context, id, mp4)
            } else {
                // Remux failed: keep the joined TS, which plays on its own.
                mp4.discard(context)
                sink = null
                val ts = Sink.create(context, "$base.ts", "video/mp2t").also { sink = it }
                ts.stream().use { out -> joined.inputStream().use { it.copyTo(out, 1 shl 16) } }
                done(context, id, ts)
            }
        } catch (e: CancellationException) {
            sink?.discard(context)
            update(id) { if (it.active) it.copy(state = State.CANCELLED, speed = 0) else it }
            throw e
        } catch (e: Throwable) {
            Log.w(TAG, "download failed: ${e.javaClass.simpleName}: ${e.message}")
            sink?.discard(context)
            update(id) { it.copy(state = State.FAILED, speed = 0, error = e.message ?: e.javaClass.simpleName) }
        } finally {
            temp?.delete()
        }
    }

    private fun done(context: Context, id: Long, file: Sink) {
        file.publish(context)
        update(id) { it.copy(state = State.DONE, progress = 1f, speed = 0, output = file.uri, fileName = file.name) }
    }

    private fun request(url: String) = Request.Builder().url(url).header("User-Agent", UA).build()

    private fun fetchText(url: String): String =
        http.newCall(request(url)).execute().use { r ->
            if (!r.isSuccessful) throw IllegalStateException("HTTP ${r.code}")
            r.body?.string() ?: ""
        }

    private fun fetchBytes(url: String): ByteArray =
        http.newCall(request(url)).execute().use { r ->
            if (!r.isSuccessful) throw IllegalStateException("HTTP ${r.code}")
            r.body?.bytes() ?: ByteArray(0)
        }

    private suspend fun fetchWithRetry(url: String): ByteArray {
        var last: Throwable? = null
        repeat(4) { attempt ->
            try {
                return fetchBytes(url)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Throwable) {
                last = e
                delay(600L * (attempt + 1))
            }
        }
        throw last ?: IllegalStateException("fetch failed")
    }

    /** A window permit is taken before an index, so the lowest unwritten segment can't starve. */
    private suspend fun fetchSegments(id: Long, segments: List<String>, out: OutputStream) = coroutineScope {
        val n = segments.size
        val window = Semaphore(WINDOW)
        val next = AtomicInteger(0)
        val ready = ConcurrentHashMap<Int, ByteArray>()
        val signal = Channel<Unit>(Channel.CONFLATED)
        val bytes = AtomicLong(0)
        val started = System.nanoTime()
        val workers = List(minOf(WORKERS, n)) {
            launch {
                while (true) {
                    window.acquire()
                    val i = next.getAndIncrement()
                    if (i >= n) {
                        window.release()
                        break
                    }
                    val data = fetchWithRetry(segments[i])
                    bytes.addAndGet(data.size.toLong())
                    ready[i] = data
                    signal.trySend(Unit)
                }
            }
        }
        var written = 0
        var lastReport = 0L
        while (written < n) {
            val data = ready.remove(written)
            if (data == null) {
                signal.receive()
                continue
            }
            out.write(data)
            window.release()
            written++
            val now = System.nanoTime()
            if (now - lastReport > 250_000_000L || written == n) {
                lastReport = now
                val secs = ((now - started) / 1e9).coerceAtLeast(0.1)
                val b = bytes.get()
                update(id) { it.copy(progress = written.toFloat() / n, bytes = b, speed = (b / secs).toLong()) }
            }
        }
        workers.forEach { it.join() }
    }

    private suspend fun copyDirect(id: Long, url: String, out: OutputStream) = coroutineScope {
        http.newCall(request(url)).execute().use { r ->
            if (!r.isSuccessful) throw IllegalStateException("HTTP ${r.code}")
            val body = r.body ?: throw IllegalStateException("empty body")
            val total = body.contentLength()
            val started = System.nanoTime()
            var done = 0L
            var lastReport = 0L
            val buf = ByteArray(1 shl 16)
            out.use { o ->
                body.byteStream().use { input ->
                    while (true) {
                        ensureActive()
                        val k = input.read(buf)
                        if (k < 0) break
                        o.write(buf, 0, k)
                        done += k
                        val now = System.nanoTime()
                        if (now - lastReport > 250_000_000L) {
                            lastReport = now
                            val secs = ((now - started) / 1e9).coerceAtLeast(0.1)
                            val d = done
                            update(id) {
                                it.copy(
                                    progress = if (total > 0) d.toFloat() / total else 0f,
                                    bytes = d,
                                    speed = (d / secs).toLong(),
                                )
                            }
                        }
                    }
                }
            }
        }
    }

    private suspend fun remux(id: Long, input: File, sink: Sink, durationSec: Double): Boolean = coroutineScope {
        val extractor = MediaExtractor()
        var muxer: MediaMuxer? = null
        try {
            extractor.setDataSource(input.absolutePath)
            muxer = sink.muxer()
            val map = HashMap<Int, Int>()
            var maxInput = 1 shl 20
            for (t in 0 until extractor.trackCount) {
                val f = extractor.getTrackFormat(t)
                val mime = f.getString(MediaFormat.KEY_MIME) ?: continue
                if (!mime.startsWith("video/") && !mime.startsWith("audio/")) continue
                // Only the first video and first audio track.
                if (map.keys.any { extractor.getTrackFormat(it).getString(MediaFormat.KEY_MIME)?.substringBefore('/') == mime.substringBefore('/') }) continue
                if (f.containsKey(MediaFormat.KEY_MAX_INPUT_SIZE)) maxInput = maxOf(maxInput, f.getInteger(MediaFormat.KEY_MAX_INPUT_SIZE))
                map[t] = muxer.addTrack(f)
                extractor.selectTrack(t)
            }
            if (map.isEmpty()) return@coroutineScope false
            muxer.start()

            val buffer = ByteBuffer.allocate(maxInput)
            val info = MediaCodec.BufferInfo()
            var origin = Long.MIN_VALUE
            val totalUs = (durationSec * 1_000_000).toLong().coerceAtLeast(1)
            var lastReport = 0L
            while (true) {
                ensureActive()
                val track = extractor.sampleTrackIndex
                if (track < 0) break
                val size = extractor.readSampleData(buffer, 0)
                if (size < 0) break
                val time = extractor.sampleTime
                if (origin == Long.MIN_VALUE) origin = time
                info.offset = 0
                info.size = size
                info.presentationTimeUs = (time - origin).coerceAtLeast(0)
                info.flags = if (extractor.sampleFlags and MediaExtractor.SAMPLE_FLAG_SYNC != 0) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0
                map[track]?.let { muxer.writeSampleData(it, buffer, info) }
                extractor.advance()
                val now = System.nanoTime()
                if (now - lastReport > 250_000_000L) {
                    lastReport = now
                    val p = (info.presentationTimeUs.toFloat() / totalUs).coerceIn(0f, 1f)
                    update(id) { it.copy(progress = p) }
                }
            }
            muxer.stop()
            true
        } finally {
            runCatching { muxer?.release() }
            extractor.release()
            sink.closeMuxer()
        }
    }

    private fun isHls(url: String): Boolean {
        // Kick's signed manifests have no extension, so anything but .mp4 is treated as a playlist.
        return !url.substringBefore('?').lowercase().endsWith(".mp4")
    }

    private fun parseMaster(text: String, base: String): List<Variant> {
        val lines = text.lines()
        val out = ArrayList<Variant>()
        for ((i, raw) in lines.withIndex()) {
            val info = raw.trim()
            if (!info.startsWith("#EXT-X-STREAM-INF:")) continue
            val uri = lines.drop(i + 1).firstOrNull { it.isNotBlank() && !it.trim().startsWith("#") }?.trim() ?: continue
            val video = Regex("VIDEO=\"([^\"]+)\"").find(info)?.groupValues?.get(1)
            val size = Regex("RESOLUTION=(\\d+)x(\\d+)").find(info)?.groupValues
            val height = size?.get(2)
            val bandwidth = Regex("(?<![-A-Z])BANDWIDTH=(\\d+)").find(info)?.groupValues?.get(1)?.toLongOrNull() ?: 0L
            val average = Regex("AVERAGE-BANDWIDTH=(\\d+)").find(info)?.groupValues?.get(1)?.toLongOrNull() ?: 0L
            val fps = Regex("FRAME-RATE=([\\d.]+)").find(info)?.groupValues?.get(1)?.toDoubleOrNull()
            val label = when {
                height != null -> "${height}p" + if (fps != null && fps > 31) Math.round(fps).toString() else ""
                video != null -> video
                else -> "${bandwidth / 1000} kbps"
            }
            var url = resolve(base, uri)
            // Kick lists some renditions as a folder: its playlist is inside.
            val path = url.substringBefore('?')
            if (!path.endsWith(".m3u8")) {
                url = path.trimEnd('/') + "/playlist.m3u8" + url.substring(path.length)
            }
            if (out.none { it.url == url }) {
                out += Variant(label, url, bandwidth, average, size?.get(1)?.toIntOrNull() ?: 0, height?.toIntOrNull() ?: 0)
            }
        }
        return out.sortedByDescending { it.bandwidth }
    }

    private class Media(val segments: List<String>, val init: String?, val duration: Double, val encrypted: Boolean)

    private fun parseMedia(text: String, base: String): Media {
        val segments = ArrayList<String>()
        var init: String? = null
        var duration = 0.0
        var encrypted = false
        for (raw in text.lines()) {
            val line = raw.trim()
            when {
                line.startsWith("#EXTINF:") ->
                    duration += line.removePrefix("#EXTINF:").substringBefore(',').toDoubleOrNull() ?: 0.0
                line.startsWith("#EXT-X-MAP:") ->
                    init = Regex("URI=\"([^\"]+)\"").find(line)?.groupValues?.get(1)?.let { resolve(base, it) }
                line.startsWith("#EXT-X-KEY:") ->
                    if (!line.contains("METHOD=NONE")) encrypted = true
                line.isNotEmpty() && !line.startsWith("#") -> segments += resolve(base, line)
            }
        }
        return Media(segments, init, duration, encrypted)
    }

    private fun resolve(base: String, ref: String): String =
        runCatching { java.net.URI(base).resolve(ref.replace(" ", "%20")).toString() }.getOrDefault(ref)

    private fun safeName(s: String): String {
        val n = java.text.Normalizer.normalize(s, java.text.Normalizer.Form.NFD)
            .replace(Regex("\\p{M}+"), "")
            .replace('ı', 'i')
            .replace(Regex("[^A-Za-z0-9]+"), "_")
            .trim('_')
            .lowercase()
        return n.ifEmpty { "kciktv" }
    }

    // Movies/KCIKTV via MediaStore on Android 10+, else the app's own Movies folder; no storage permission needed.

    private class Sink private constructor(
        val name: String,
        val uri: Uri,
        private val file: File?,
    ) {
        private var pfd: android.os.ParcelFileDescriptor? = null

        fun stream(): OutputStream = if (file != null) file.outputStream().buffered(1 shl 16)
        else appContext!!.contentResolver.openOutputStream(uri, "w")!!.buffered(1 shl 16)

        fun muxer(): MediaMuxer {
            if (file != null) return MediaMuxer(file.absolutePath, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
            val fd = appContext!!.contentResolver.openFileDescriptor(uri, "rw")!!
            pfd = fd
            return if (Build.VERSION.SDK_INT >= 26) MediaMuxer(fd.fileDescriptor, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
            else throw IllegalStateException("muxer needs a path")
        }

        fun closeMuxer() {
            runCatching { pfd?.close() }
            pfd = null
        }

        fun publish(context: Context) {
            if (file == null && Build.VERSION.SDK_INT >= 29) {
                val v = ContentValues().apply { put(MediaStore.Video.Media.IS_PENDING, 0) }
                context.contentResolver.update(uri, v, null, null)
            } else if (file != null) {
                android.media.MediaScannerConnection.scanFile(context, arrayOf(file.absolutePath), null, null)
            }
        }

        fun discard(context: Context) {
            closeMuxer()
            if (file != null) file.delete()
            else runCatching { context.contentResolver.delete(uri, null, null) }
        }

        companion object {
            var appContext: Context? = null

            fun create(context: Context, name: String, mime: String): Sink {
                appContext = context.applicationContext
                if (Build.VERSION.SDK_INT >= 29) {
                    val v = ContentValues().apply {
                        put(MediaStore.Video.Media.DISPLAY_NAME, name)
                        put(MediaStore.Video.Media.MIME_TYPE, mime)
                        put(MediaStore.Video.Media.RELATIVE_PATH, "${Environment.DIRECTORY_MOVIES}/$FOLDER")
                        put(MediaStore.Video.Media.IS_PENDING, 1)
                    }
                    val uri = context.contentResolver.insert(MediaStore.Video.Media.EXTERNAL_CONTENT_URI, v)
                        ?: throw IllegalStateException("can't create the file")
                    return Sink(name, uri, null)
                }
                val dir = File(context.getExternalFilesDir(Environment.DIRECTORY_MOVIES), FOLDER).apply { mkdirs() }
                val f = File(dir, name)
                return Sink(name, Uri.fromFile(f), f)
            }
        }
    }
}
