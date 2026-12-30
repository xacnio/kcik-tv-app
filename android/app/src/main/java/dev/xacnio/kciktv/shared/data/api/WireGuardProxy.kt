package dev.xacnio.kciktv.shared.data.api

import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/** App-only WireGuard run in-process by the Rust core (no VPN permission), exposed as a SOCKS5 proxy on 127.0.0.1. */
object WireGuardProxy {
    private val worker = Executors.newSingleThreadExecutor { r -> Thread(r, "wireguard").apply { isDaemon = true } }

    /** The running tunnel's local SOCKS5 port (0: none). */
    @Volatile
    var port: Int = 0
        private set

    /** Why the tunnel did not start (none when it runs or is off). */
    @Volatile
    var error: String? = null
        private set

    /** Open while a start is under way: requests wait for it instead of going out directly. */
    @Volatile
    private var starting: CountDownLatch? = null

    /** Starts the tunnel for ProxyConfig's configuration when WireGuard is on, else stops it. */
    fun apply(done: () -> Unit) {
        val conf = ProxyConfig.wireGuardConf?.takeIf { ProxyConfig.enabled && ProxyConfig.isWireGuard && it.isNotBlank() }
        val latch = CountDownLatch(1)
        if (conf != null) starting = latch
        worker.execute {
            try {
                if (conf != null) {
                    try {
                        port = uniffi.kciktv_mobile.wireguardStart(conf).toInt()
                        error = null
                    } catch (e: Exception) {
                        port = 0
                        error = e.message ?: e.javaClass.simpleName
                    }
                } else {
                    port = 0
                    error = null
                    runCatching { uniffi.kciktv_mobile.wireguardStop() }
                }
            } finally {
                latch.countDown()
                if (starting === latch) starting = null
                done()
            }
        }
    }

    /** Local port, waiting briefly for a start under way; 0 if not running (caller must fail, not bypass). Not on main. */
    fun awaitPort(): Int {
        if (port > 0) return port
        starting?.await(10, TimeUnit.SECONDS)
        return port
    }

    /** Checks a `.conf` text: its server and address, or why it is unusable. */
    fun check(conf: String): Result<uniffi.kciktv_mobile.WireGuardSummary> =
        runCatching { uniffi.kciktv_mobile.wireguardCheck(conf) }

    fun status(): uniffi.kciktv_mobile.WireGuardStatus? =
        runCatching { uniffi.kciktv_mobile.wireguardStatus() }.getOrNull()
}
