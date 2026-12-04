package dev.goodwin.device

import android.app.Activity
import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Handler
import android.os.Looper
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import app.tauri.annotation.Command
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import org.json.JSONArray
import java.util.ArrayDeque

private val Context.flutterProfiles by preferencesDataStore("FlutterSharedPreferences")
private const val serviceType = "_goodwin._tcp."
private val deviceId = Regex("[a-f0-9]{32}")

@TauriPlugin
class DevicePlugin(private val activity: Activity) : Plugin(activity) {
    private val main = Handler(Looper.getMainLooper())
    private var scan: SpeakerSearch? = null

    @Command
    fun legacyProfiles(invoke: Invoke) {
        CoroutineScope(Dispatchers.IO).launch {
            try {
                val data = activity.applicationContext.flutterProfiles.data.first()
                invoke.resolve(JSObject().put("profiles", data[stringPreferencesKey("goodwin.profiles.v1")]) as JSObject)
            } catch (error: Exception) {
                invoke.reject("Could not read saved profiles", error)
            }
        }
    }

    @Command
    fun discover(invoke: Invoke) {
        val speakerId = invoke.getArgs().opt("speakerId") as? String
        main.post {
            if (scan != null) {
                invoke.reject("Discovery already running")
                return@post
            }
            val nsd = activity.getSystemService(Context.NSD_SERVICE) as NsdManager
            val search = SpeakerSearch(nsd, main, speakerId) { speakers, error ->
                scan = null
                if (error != null) invoke.reject(error)
                else invoke.resolve(JSObject().apply { put("speakers", speakers) })
            }
            scan = search
            search.start()
        }
    }
}

@Suppress("DEPRECATION")
private class SpeakerSearch(
    private val nsd: NsdManager,
    private val main: Handler,
    private val speakerId: String?,
    private val completed: (JSONArray, String?) -> Unit,
) : NsdManager.DiscoveryListener {
    private val pending = ArrayDeque<NsdServiceInfo>()
    private val present = mutableSetOf<String>()
    private val found = linkedMapOf<String, JSObject>()
    private var resolving = false
    private var finished = false
    private val timeout = Runnable { finish(null) }

    fun start() {
        try {
            nsd.discoverServices(serviceType, NsdManager.PROTOCOL_DNS_SD, this)
            main.postDelayed(timeout, 4000)
        } catch (_: RuntimeException) { finish("Discovery unavailable") }
    }

    override fun onDiscoveryStarted(type: String) {}
    override fun onDiscoveryStopped(type: String) {}
    override fun onStopDiscoveryFailed(type: String, code: Int) {}
    override fun onStartDiscoveryFailed(type: String, code: Int) {
        main.post { finish("Discovery failed") }
    }
    override fun onServiceLost(service: NsdServiceInfo) {
        main.post { present.remove(service.serviceName); found.remove(service.serviceName) }
    }
    override fun onServiceFound(service: NsdServiceInfo) {
        main.post {
            if (!finished && present.add(service.serviceName)) {
                pending.addLast(service)
                resolveNext()
            }
        }
    }

    private fun resolveNext() {
        if (finished || resolving) return
        val next = pending.pollFirst() ?: return
        resolving = true
        val listener = object : NsdManager.ResolveListener {
            override fun onResolveFailed(service: NsdServiceInfo, code: Int) {
                main.post { resolving = false; resolveNext() }
            }
            override fun onServiceResolved(service: NsdServiceInfo) {
                main.post {
                    resolving = false
                    val id = service.attributes["id"]?.toString(Charsets.US_ASCII)
                    val host = service.host
                    if (!finished && service.serviceName in present && id != null && deviceId.matches(id)
                        && (speakerId == null || id == speakerId)
                        && service.port in 1..65535 && host != null && !host.isLoopbackAddress
                        && !host.isAnyLocalAddress && !host.isMulticastAddress && !host.isLinkLocalAddress) {
                        found[service.serviceName] = JSObject().apply {
                            put("id", id)
                            put("name", service.serviceName)
                            put("panelUrl", "http://goodwin-$id.local:${service.port}/")
                            put("addresses", JSONArray().put(host.hostAddress))
                        }
                        if (speakerId != null) {
                            finish(null)
                            return@post
                        }
                    }
                    resolveNext()
                }
            }
        }
        try { nsd.resolveService(next, listener) }
        catch (_: RuntimeException) { resolving = false; main.post { resolveNext() } }
    }

    private fun finish(error: String?) {
        if (finished) return
        finished = true
        main.removeCallbacks(timeout)
        try { nsd.stopServiceDiscovery(this) } catch (_: RuntimeException) {}
        completed(JSONArray(found.values), error)
    }
}
