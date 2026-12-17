package com.phonemirror.companion

import android.content.Context
import android.content.Intent
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.NetworkInterface
import java.util.Collections
import java.util.concurrent.atomic.AtomicBoolean

object DiscoveryEngine {
    const val DISCOVERY_PORT = 45454
    const val PC_NOTIFY_PORT = 45455

    private val running = AtomicBoolean(false)
    private val engine = LanSessionEngine()
    private val mainHandler = Handler(Looper.getMainLooper())

    @Volatile
    private var socket: DatagramSocket? = null

    @Volatile
    private var multicastLock: WifiManager.MulticastLock? = null

    val isStreaming: Boolean
        get() = engine.getState().isStreaming

    val connectedPcName: String?
        get() = engine.getState().connectedPcName

    var onConnectionRequest: ((pcName: String, pcAddress: InetAddress, pcPort: Int, nonce: String, sessionToken: String) -> Unit)? = null
    var onStreamingStateChanged: ((streaming: Boolean, pcName: String?) -> Unit)? = null

    fun getPin(): String = engine.getPin()

    fun regeneratePin(): String {
        val result = engine.regeneratePin()
        if (result.stateChanged) {
            mainHandler.post {
                onStreamingStateChanged?.invoke(false, null)
            }
        }
        return result.newPin
    }

    fun hasPendingRequest(pcAddress: InetAddress, sessionToken: String): Boolean {
        return engine.hasPendingRequest(pcAddress, sessionToken)
    }

    fun consumeOrPeekPendingRequest(): LanSessionEngine.PendingRequest? {
        return engine.peekPendingRequest()
    }

    fun cancelPendingRequest(pcAddress: InetAddress, sessionToken: String) {
        engine.cancelPendingRequest(pcAddress, sessionToken)
    }

    fun cancelPendingRequestByIp(pcIp: String, sessionToken: String) {
        engine.cancelPendingRequestByIp(pcIp, sessionToken)
    }

    fun getDeviceName(context: Context): String {
        try {
            val globalName = Settings.Global.getString(context.contentResolver, "device_name")
            if (!globalName.isNullOrBlank()) {
                return LanCrypto.sanitizeField(globalName, fallback = "Android")
            }
        } catch (_: Exception) {}
        val manufacturer = Build.MANUFACTURER?.replaceFirstChar { it.uppercase() } ?: ""
        val model = Build.MODEL ?: "Android"
        val combined = if (model.startsWith(manufacturer, ignoreCase = true)) {
            model
        } else {
            "$manufacturer $model".trim()
        }
        return LanCrypto.sanitizeField(combined, fallback = "Android")
    }

    fun getWifiIpAddress(): String? {
        try {
            val interfaces = Collections.list(NetworkInterface.getNetworkInterfaces())
            for (intf in interfaces) {
                if (!intf.isUp || intf.isLoopback) continue
                if (intf.name.contains("wlan") || intf.name.contains("ap") || intf.name.contains("eth")) {
                    val addrs = Collections.list(intf.inetAddresses)
                    for (addr in addrs) {
                        val host = addr.hostAddress ?: continue
                        if (!addr.isLoopbackAddress && !host.contains(':')) {
                            return host
                        }
                    }
                }
            }
        } catch (_: Exception) {}
        return null
    }

    fun buildPayload(context: Context, adbPort: Int = 5555): String? {
        val ip = getWifiIpAddress() ?: return null
        val name = getDeviceName(context)
        return "PHONEMIRROR_HERE|$name|$ip|$adbPort"
    }

    fun respondToPcRequest(
        context: Context,
        accepted: Boolean,
        pcName: String,
        pcAddress: InetAddress,
        pcPort: Int,
        nonce: String,
        sessionToken: String
    ) {
        val result = engine.respondToUserDecision(
            accepted = accepted,
            pcName = pcName,
            pcAddress = pcAddress,
            pcPort = pcPort,
            nonce = nonce,
            sessionToken = sessionToken
        ) ?: return

        mainHandler.post {
            onStreamingStateChanged?.invoke(result.isStreaming, result.connectedPcName)
        }

        sendUdpAsync(result.replyPayload, result.targetAddress, result.targetPort)
    }

    fun stopStreamingFromPhone(context: Context) {
        val appCtx = context.applicationContext
        val stopPacket = engine.stopFromPhone(
            deviceName = getDeviceName(appCtx),
            localWifiIp = getWifiIpAddress(),
            pcNotifyPort = PC_NOTIFY_PORT
        )

        mainHandler.post {
            onStreamingStateChanged?.invoke(false, null)
        }

        if (stopPacket != null) {
            // Unicast strictly to authorizedPcIp:45455 (never broadcast 255.255.255.255).
            sendUdpAsync(stopPacket.payload, stopPacket.targetAddress, stopPacket.targetPort)
        }
    }

    fun start(context: Context) {
        val appCtx = context.applicationContext
        if (running.getAndSet(true)) return

        acquireMulticastLock(appCtx)

        // Thread 1: Escuta comandos autenticados do PC na porta 45454
        Thread {
            while (running.get()) {
                var srv: DatagramSocket? = null
                try {
                    srv = DatagramSocket(null).apply {
                        reuseAddress = true
                        broadcast = true
                        bind(InetSocketAddress(DISCOVERY_PORT))
                    }
                    socket = srv
                    val buf = ByteArray(1024)
                    while (running.get()) {
                        val pkt = DatagramPacket(buf, buf.size)
                        srv.receive(pkt)
                        val msg = String(pkt.data, 0, pkt.length, Charsets.UTF_8)
                        val action = engine.handleIncomingPacket(
                            rawMsg = msg,
                            senderAddress = pkt.address,
                            senderPort = pkt.port,
                            deviceName = getDeviceName(appCtx),
                            localWifiIp = getWifiIpAddress()
                        )
                        dispatchAction(appCtx, srv, action)
                    }
                } catch (_: Exception) {
                    try {
                        Thread.sleep(1000)
                    } catch (_: InterruptedException) {}
                } finally {
                    if (socket === srv) {
                        socket = null
                    }
                    try {
                        srv?.close()
                    } catch (_: Exception) {}
                }
            }
        }.apply { isDaemon = true; start() }

        // Thread 2: Anúncio periódico via broadcast para o PC
        Thread {
            while (running.get()) {
                announceNow(appCtx, fullSubnetSweep = false)
                try {
                    Thread.sleep(2500)
                } catch (_: Exception) {}
            }
        }.apply { isDaemon = true; start() }
    }

    private fun dispatchAction(
        appCtx: Context,
        srv: DatagramSocket,
        action: LanSessionEngine.PacketAction
    ) {
        when (action) {
            is LanSessionEngine.PacketAction.Ignore -> Unit

            is LanSessionEngine.PacketAction.DiscoveryReply -> {
                val data = action.payload.toByteArray(Charsets.UTF_8)
                try {
                    srv.send(DatagramPacket(data, data.size, action.targetAddress, action.targetPort))
                } catch (_: Exception) {}
                try {
                    srv.send(DatagramPacket(data, data.size, action.targetAddress, PC_NOTIFY_PORT))
                } catch (_: Exception) {}
            }

            is LanSessionEngine.PacketAction.Reply -> {
                val data = action.payload.toByteArray(Charsets.UTF_8)
                try {
                    srv.send(DatagramPacket(data, data.size, action.targetAddress, action.targetPort))
                } catch (_: Exception) {}
                val autoPc = action.autoAcceptedPcName
                if (autoPc != null) {
                    mainHandler.post {
                        onStreamingStateChanged?.invoke(true, autoPc)
                    }
                }
            }

            is LanSessionEngine.PacketAction.PromptUser -> {
                mainHandler.post {
                    if (!engine.hasPendingRequest(action.pcAddress, action.sessionToken)) {
                        return@post
                    }
                    val callback = onConnectionRequest
                    if (callback != null) {
                        callback.invoke(
                            action.pcName,
                            action.pcAddress,
                            action.pcPort,
                            action.nonce,
                            action.sessionToken
                        )
                    } else {
                        try {
                            val i = Intent(appCtx, MainActivity::class.java).apply {
                                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
                                putExtra("request_pc_name", action.pcName)
                                putExtra("request_pc_ip", action.pcAddress.hostAddress)
                                putExtra("request_pc_port", action.pcPort)
                                putExtra("request_nonce", action.nonce)
                                putExtra("request_session_token", action.sessionToken)
                            }
                            appCtx.startActivity(i)
                        } catch (_: Exception) {
                            engine.cancelPendingRequest(action.pcAddress, action.sessionToken)
                        }
                    }
                }
            }

            is LanSessionEngine.PacketAction.SessionStopped -> {
                if (action.stateChanged) {
                    mainHandler.post {
                        onStreamingStateChanged?.invoke(false, null)
                    }
                }
            }
        }
    }

    private fun sendUdpAsync(payload: String, targetAddress: InetAddress, targetPort: Int) {
        Thread {
            try {
                val data = payload.toByteArray(Charsets.UTF_8)
                val activeSrv = socket
                if (activeSrv != null && !activeSrv.isClosed) {
                    activeSrv.send(DatagramPacket(data, data.size, targetAddress, targetPort))
                } else {
                    DatagramSocket().use { s ->
                        s.send(DatagramPacket(data, data.size, targetAddress, targetPort))
                    }
                }
            } catch (_: Exception) {}
        }.apply { isDaemon = true; start() }
    }

    private fun acquireMulticastLock(appCtx: Context) {
        try {
            val wifiMgr = appCtx.getSystemService(Context.WIFI_SERVICE) as? WifiManager ?: return
            val lock = wifiMgr.createMulticastLock("PhoneMirrorDiscovery").apply {
                setReferenceCounted(false)
                acquire()
            }
            multicastLock = lock
        } catch (_: Exception) {}
    }

    fun announceNow(context: Context, fullSubnetSweep: Boolean = true) {
        val appCtx = context.applicationContext
        Thread {
            try {
                val payload = buildPayload(appCtx) ?: return@Thread
                val ip = getWifiIpAddress() ?: return@Thread
                val data = payload.toByteArray(Charsets.UTF_8)
                DatagramSocket().use { s ->
                    s.broadcast = true
                    try {
                        s.send(
                            DatagramPacket(
                                data,
                                data.size,
                                InetAddress.getByName("255.255.255.255"),
                                PC_NOTIFY_PORT
                            )
                        )
                    } catch (_: Exception) {}

                    val parts = ip.split(".")
                    if (parts.size == 4) {
                        val prefix = "${parts[0]}.${parts[1]}.${parts[2]}"
                        try {
                            s.send(
                                DatagramPacket(
                                    data,
                                    data.size,
                                    InetAddress.getByName("$prefix.255"),
                                    PC_NOTIFY_PORT
                                )
                            )
                        } catch (_: Exception) {}

                        if (fullSubnetSweep) {
                            for (host in 1..254) {
                                val targetIp = "$prefix.$host"
                                if (targetIp == ip) continue
                                try {
                                    s.send(
                                        DatagramPacket(
                                            data,
                                            data.size,
                                            InetAddress.getByName(targetIp),
                                            PC_NOTIFY_PORT
                                        )
                                    )
                                } catch (_: Exception) {}
                            }
                        }
                    }
                }
            } catch (_: Exception) {}
        }.apply { isDaemon = true; start() }
    }
}
