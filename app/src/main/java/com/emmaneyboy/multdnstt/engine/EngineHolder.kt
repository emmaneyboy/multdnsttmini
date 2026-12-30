package com.emmaneyboy.multdnstt.engine

import com.emmaneyboy.multdnstt.data.LogRepository
import com.emmaneyboy.multdnstt.vpn.HevTunnel
import kotlinx.serialization.json.Json
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock

/** Kotlin callback used by the Rust core to protect outbound sockets through VpnService. */
interface SocketProtector {
    fun protect(fd: Int): Boolean
}

/** Kotlin callback used by the Rust core to resolve hev mapped-DNS synthetic addresses. */
interface MappedDNSResolver {
    fun lookupMappedDNS(ip: String): String
}

/**
 * JNI bindings to the Rust core (`libmultdnstt_core.so`), declared in this
 * file on purpose so EngineHolder stays the only owner of the native engine.
 */
private object RustNative {
    init {
        System.loadLibrary("multdnstt_core")
    }

    external fun nativeNewEngine(configJson: String): Long
    external fun nativeSetProtector(handle: Long, protector: SocketProtector)
    external fun nativeSetMappedDnsResolver(handle: Long, resolver: MappedDNSResolver)
    external fun nativeStart(handle: Long)
    external fun nativeStop(handle: Long)
    external fun nativeClose(handle: Long)
    external fun nativeIsRunning(handle: Long): Boolean
    external fun nativeUpdateConfig(handle: Long, configJson: String): String
    external fun nativeSnapshot(handle: Long): String
    external fun nativeDrainLogs(handle: Long): String
    external fun nativeResetStats(handle: Long)
    external fun nativePing(handle: Long, requestJson: String): String
    external fun nativeNotifyNetworkChange(handle: Long)
    external fun nativeReconnectAll(handle: Long)
    external fun nativeRecoverClone(handle: Long, id: String): Boolean
}

/**
 * Owns the single Rust engine instance. All lifecycle transitions are
 * serialised; read-only telemetry calls use the volatile handle so UI polling
 * never blocks a start/stop on the main thread.
 */
object EngineHolder {

    private val json = Json { ignoreUnknownKeys = true }
    private val lifecycle = ReentrantLock()

    @Volatile
    private var engineHandle: Long = 0L

    private val mappedDNSResolver = object : MappedDNSResolver {
        override fun lookupMappedDNS(ip: String): String = HevTunnel.lookupMappedDNS(ip)
    }

    fun current(): Boolean = engineHandle != 0L

    private fun dispose(handle: Long) {
        if (handle == 0L) return
        runCatching { RustNative.nativeStop(handle) }
        runCatching { RustNative.nativeClose(handle) }
    }

    /**
     * Deliberate full engine start/restart. The replacement engine handle and
     * its callbacks are constructed before the old engine is stopped, so an
     * invalid configuration never drops a running tunnel. The old engine
     * releases its fixed SOCKS/hev listener ports immediately before the
     * replacement starts binding them, and is restarted if the replacement
     * cannot come up. Normal clone reconnects use [reconnectAll] instead.
     */
    @Throws(Exception::class)
    fun start(configJson: String, protector: SocketProtector) = lifecycle.withLock {
        val created = RustNative.nativeNewEngine(configJson)
        try {
            RustNative.nativeSetProtector(created, protector)
            RustNative.nativeSetMappedDnsResolver(created, mappedDNSResolver)
        } catch (t: Throwable) {
            runCatching { RustNative.nativeClose(created) }
            throw t
        }
        val previous = engineHandle
        if (previous != 0L) {
            // Both engines bind the same fixed SOCKS port, so the old one must
            // release it first. It stays reachable for rollback until the new
            // engine has started successfully.
            runCatching { RustNative.nativeStop(previous) }
        }
        try {
            RustNative.nativeStart(created)
        } catch (t: Throwable) {
            runCatching { RustNative.nativeClose(created) }
            if (previous != 0L) {
                runCatching { RustNative.nativeStart(previous) }
            }
            throw t
        }
        engineHandle = created
        if (previous != 0L) {
            runCatching { RustNative.nativeClose(previous) }
        }
    }

    fun stop() {
        lifecycle.withLock {
            val old = engineHandle
            engineHandle = 0L
            dispose(old)
        }
    }

    /**
     * Rebuilds clone transports inside the existing engine. This never stops
     * the engine, the VPN service or the Android TUN device.
     */
    fun reconnectAll(): Boolean = lifecycle.withLock {
        val handle = engineHandle
        if (handle == 0L) return@withLock false
        return@withLock runCatching { RustNative.nativeReconnectAll(handle) }
            .onFailure { LogRepository.local("warn", "engine", "clone reconnect request failed: ${it.message}") }
            .isSuccess
    }

    fun isRunning(): Boolean {
        val handle = engineHandle
        if (handle == 0L) return false
        return runCatching { RustNative.nativeIsRunning(handle) }.getOrDefault(false)
    }

    fun snapshot(): EngineSnapshot? {
        val handle = engineHandle
        if (handle == 0L) return null
        return runCatching { json.decodeFromString(EngineSnapshot.serializer(), RustNative.nativeSnapshot(handle)) }
            .getOrNull()
    }

    fun drainLogs(): List<LogLine> {
        val handle = engineHandle
        if (handle == 0L) return emptyList()
        return runCatching {
            json.decodeFromString(kotlinx.serialization.builtins.ListSerializer(LogLine.serializer()), RustNative.nativeDrainLogs(handle))
        }.getOrDefault(emptyList())
    }

    fun resetStats() {
        val handle = engineHandle
        if (handle != 0L) runCatching { RustNative.nativeResetStats(handle) }
    }

    fun notifyNetworkChange() {
        lifecycle.withLock {
            val handle = engineHandle
            if (handle != 0L) runCatching { RustNative.nativeNotifyNetworkChange(handle) }
        }
    }

    fun updateConfig(configJson: String): ReconcileReport? = lifecycle.withLock {
        val handle = engineHandle
        if (handle == 0L) return@withLock null
        return@withLock runCatching {
            val raw = RustNative.nativeUpdateConfig(handle, configJson)
            json.decodeFromString(ReconcileReport.serializer(), raw)
        }.onFailure {
            LogRepository.local("error", "engine", "reconcile failed: ${it.message}")
        }.getOrNull()
    }

    fun ping(request: PingRequest): PingReport? {
        val handle = engineHandle
        if (handle == 0L) return null
        return runCatching {
            json.decodeFromString(PingReport.serializer(), RustNative.nativePing(handle, json.encodeToString(PingRequest.serializer(), request)))
        }.getOrNull()
    }

    fun recoverClone(id: String): Boolean = lifecycle.withLock {
        val handle = engineHandle
        if (handle == 0L) return@withLock false
        return@withLock runCatching { RustNative.nativeRecoverClone(handle, id) }.getOrDefault(false)
    }
}
