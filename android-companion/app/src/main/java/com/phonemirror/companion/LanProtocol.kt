package com.phonemirror.companion

import java.net.InetAddress
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Locale
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

object LanCrypto {
    private const val HEX_CHARS = "0123456789abcdef"

    fun generatePin(random: SecureRandom = SecureRandom()): String {
        return String.format(Locale.US, "%06d", random.nextInt(1_000_000))
    }

    fun generateHex16(random: SecureRandom = SecureRandom()): String {
        val bytes = ByteArray(16)
        random.nextBytes(bytes)
        return bytesToHex(bytes)
    }

    fun isValidHex16(value: String): Boolean {
        if (value.length != 32) return false
        for (c in value) {
            if (c !in '0'..'9' && c !in 'a'..'f') return false
        }
        return true
    }

    fun isValidSha256Hex(value: String): Boolean {
        if (value.length != 64) return false
        for (c in value) {
            if (c !in '0'..'9' && c !in 'a'..'f') return false
        }
        return true
    }

    fun hmacSha256Hex(key: String, message: String): String {
        val mac = Mac.getInstance("HmacSHA256")
        val secretKey = SecretKeySpec(key.toByteArray(Charsets.UTF_8), "HmacSHA256")
        mac.init(secretKey)
        val digest = mac.doFinal(message.toByteArray(Charsets.UTF_8))
        return bytesToHex(digest)
    }

    fun constantTimeHexEquals(a: String, b: String): Boolean {
        if (!isValidSha256Hex(a) || !isValidSha256Hex(b)) return false
        return MessageDigest.isEqual(
            a.toByteArray(Charsets.US_ASCII),
            b.toByteArray(Charsets.US_ASCII)
        )
    }

    fun hasControlChars(raw: String): Boolean {
        return raw.contains('\r') || raw.contains('\n')
    }

    fun sanitizeField(raw: String, fallback: String = ""): String {
        val cleaned = raw
            .replace("|", "")
            .replace("\r", "")
            .replace("\n", "")
            .trim()
        return cleaned.ifEmpty { fallback }
    }

    private fun bytesToHex(bytes: ByteArray): String {
        val out = CharArray(bytes.size * 2)
        for (i in bytes.indices) {
            val v = bytes[i].toInt() and 0xFF
            out[i * 2] = HEX_CHARS[v ushr 4]
            out[i * 2 + 1] = HEX_CHARS[v and 0x0F]
        }
        return String(out)
    }
}

class LanSessionEngine(
    private val random: SecureRandom = SecureRandom(),
    private val nanoTimeProvider: () -> Long = System::nanoTime,
    private val pendingRequestTtlNanos: Long = DEFAULT_PENDING_REQUEST_TTL_NANOS
) {

    companion object {
        const val DEFAULT_PENDING_REQUEST_TTL_NANOS = 30_000_000_000L
        const val MAX_REJECTED_TOKENS = 32
    }

    data class SessionSnapshot(
        val isStreaming: Boolean,
        val connectedPcName: String?,
        val authorizedPcIp: InetAddress?,
        val authorizedSessionToken: String?,
        val currentPin: String
    )

    data class PinRotationResult(
        val newPin: String,
        val stateChanged: Boolean
    )

    data class PendingRequest(
        val pcName: String,
        val pcAddress: InetAddress,
        val pcPort: Int,
        val nonce: String,
        val sessionToken: String,
        val createdAtNanos: Long = 0L
    )

    sealed class PacketAction {
        data object Ignore : PacketAction()

        data class DiscoveryReply(
            val payload: String,
            val targetAddress: InetAddress,
            val targetPort: Int
        ) : PacketAction()

        data class Reply(
            val payload: String,
            val targetAddress: InetAddress,
            val targetPort: Int,
            val autoAcceptedPcName: String? = null
        ) : PacketAction()

        data class PromptUser(
            val pcName: String,
            val pcAddress: InetAddress,
            val pcPort: Int,
            val nonce: String,
            val sessionToken: String
        ) : PacketAction()

        data class SessionStopped(
            val stateChanged: Boolean
        ) : PacketAction()
    }

    data class DecisionResult(
        val replyPayload: String,
        val targetAddress: InetAddress,
        val targetPort: Int,
        val isStreaming: Boolean,
        val connectedPcName: String?
    )

    data class PhoneStopPacket(
        val targetAddress: InetAddress,
        val targetPort: Int,
        val payload: String
    )

    private val lock = Any()
    private var currentPin: String = LanCrypto.generatePin(random)
    private var isStreaming: Boolean = false
    private var connectedPcName: String? = null
    private var authorizedPcIp: InetAddress? = null
    private var authorizedSessionToken: String? = null
    private var pendingRequest: PendingRequest? = null
    private val rejectedTokens: LinkedHashSet<Pair<InetAddress, String>> = LinkedHashSet()

    private fun expireStalePendingLocked(nowNanos: Long = nanoTimeProvider()): PendingRequest? {
        val current = pendingRequest ?: return null
        if (nowNanos - current.createdAtNanos >= pendingRequestTtlNanos) {
            pendingRequest = null
            return null
        }
        return current
    }

    fun getPin(): String = synchronized(lock) { currentPin }

    fun getState(): SessionSnapshot = synchronized(lock) {
        SessionSnapshot(
            isStreaming = isStreaming,
            connectedPcName = connectedPcName,
            authorizedPcIp = authorizedPcIp,
            authorizedSessionToken = authorizedSessionToken,
            currentPin = currentPin
        )
    }

    fun regeneratePin(): PinRotationResult = synchronized(lock) {
        currentPin = LanCrypto.generatePin(random)
        val wasStreaming = isStreaming
        isStreaming = false
        connectedPcName = null
        authorizedPcIp = null
        authorizedSessionToken = null
        pendingRequest = null
        rejectedTokens.clear()
        PinRotationResult(newPin = currentPin, stateChanged = wasStreaming)
    }

    fun hasPendingRequest(pcAddress: InetAddress, sessionToken: String): Boolean = synchronized(lock) {
        val current = expireStalePendingLocked() ?: return false
        current.pcAddress == pcAddress && current.sessionToken == sessionToken
    }

    fun peekPendingRequest(): PendingRequest? = synchronized(lock) {
        expireStalePendingLocked()
    }

    fun cancelPendingRequest(pcAddress: InetAddress, sessionToken: String) = synchronized(lock) {
        val current = expireStalePendingLocked()
        if (current != null && current.pcAddress == pcAddress && current.sessionToken == sessionToken) {
            pendingRequest = null
        }
    }

    fun cancelPendingRequestByIp(pcIp: String, sessionToken: String) = synchronized(lock) {
        val current = expireStalePendingLocked()
        if (current != null && current.pcAddress.hostAddress == pcIp && current.sessionToken == sessionToken) {
            pendingRequest = null
        }
    }

    fun handleIncomingPacket(
        rawMsg: String,
        senderAddress: InetAddress,
        senderPort: Int,
        deviceName: String,
        localWifiIp: String?,
        adbPort: Int = 5555
    ): PacketAction {
        val msg = rawMsg.trim()
        if (msg.isEmpty()) return PacketAction.Ignore

        return when {
            msg == "PHONEMIRROR_DISCOVER" || msg.startsWith("PHONEMIRROR_DISCOVER|") -> {
                val ip = localWifiIp?.takeIf { it.isNotBlank() } ?: return PacketAction.Ignore
                val safeName = LanCrypto.sanitizeField(deviceName, fallback = "Android")
                val safeIp = LanCrypto.sanitizeField(ip)
                if (safeIp.isEmpty()) return PacketAction.Ignore
                PacketAction.DiscoveryReply(
                    payload = "PHONEMIRROR_HERE|$safeName|$safeIp|$adbPort",
                    targetAddress = senderAddress,
                    targetPort = senderPort
                )
            }

            msg.startsWith("PHONEMIRROR_REQUEST_STREAM|") -> {
                handleRequestStream(msg, senderAddress, senderPort)
            }

            msg.startsWith("PHONEMIRROR_PING|") -> {
                handlePing(msg, senderAddress, senderPort)
            }

            msg.startsWith("PHONEMIRROR_PC_STOP|") -> {
                handlePcStop(msg, senderAddress)
            }

            else -> PacketAction.Ignore
        }
    }

    private fun handleRequestStream(
        msg: String,
        senderAddress: InetAddress,
        senderPort: Int
    ): PacketAction {
        val parts = msg.split("|")
        if (parts.size != 5 || parts[0] != "PHONEMIRROR_REQUEST_STREAM") {
            val safeNonce = parts.getOrNull(2)?.let { LanCrypto.sanitizeField(it) } ?: ""
            return PacketAction.Reply(
                payload = "PHONEMIRROR_AUTH_FAILED|$safeNonce",
                targetAddress = senderAddress,
                targetPort = senderPort
            )
        }

        val rawPcName = parts[1]
        val nonce = parts[2]
        val sessionToken = parts[3]
        val sig = parts[4]

        if (LanCrypto.hasControlChars(rawPcName) ||
            !LanCrypto.isValidHex16(nonce) ||
            !LanCrypto.isValidHex16(sessionToken)
        ) {
            return PacketAction.Reply(
                payload = "PHONEMIRROR_AUTH_FAILED|${LanCrypto.sanitizeField(nonce)}",
                targetAddress = senderAddress,
                targetPort = senderPort
            )
        }

        val displayPcName = LanCrypto.sanitizeField(rawPcName, fallback = "Computador PC")
        val signedPayload = "REQ|$rawPcName|$nonce|$sessionToken"

        synchronized(lock) {
            val nowNanos = nanoTimeProvider()
            expireStalePendingLocked(nowNanos)

            val expectedSig = LanCrypto.hmacSha256Hex(currentPin, signedPayload)
            if (!LanCrypto.constantTimeHexEquals(sig, expectedSig)) {
                return PacketAction.Reply(
                    payload = "PHONEMIRROR_AUTH_FAILED|$nonce",
                    targetAddress = senderAddress,
                    targetPort = senderPort
                )
            }

            if (isStreaming && senderAddress == authorizedPcIp && sessionToken == authorizedSessionToken) {
                connectedPcName = displayPcName
                val respSig = LanCrypto.hmacSha256Hex(currentPin, "ACCEPT|$nonce|$sessionToken")
                return PacketAction.Reply(
                    payload = "PHONEMIRROR_ACCEPT|$nonce|$respSig",
                    targetAddress = senderAddress,
                    targetPort = senderPort,
                    autoAcceptedPcName = displayPcName
                )
            }

            if (rejectedTokens.contains(senderAddress to sessionToken)) {
                val respSig = LanCrypto.hmacSha256Hex(currentPin, "REJECT|$nonce|$sessionToken")
                return PacketAction.Reply(
                    payload = "PHONEMIRROR_REJECT|$nonce|$respSig",
                    targetAddress = senderAddress,
                    targetPort = senderPort
                )
            }

            val currentPending = expireStalePendingLocked(nowNanos)
            if (currentPending != null) {
                if (currentPending.pcAddress == senderAddress && currentPending.sessionToken == sessionToken) {
                    pendingRequest = currentPending.copy(
                        pcName = displayPcName,
                        pcPort = senderPort,
                        nonce = nonce,
                        createdAtNanos = nowNanos
                    )
                }
                return PacketAction.Ignore
            }

            pendingRequest = PendingRequest(
                pcName = displayPcName,
                pcAddress = senderAddress,
                pcPort = senderPort,
                nonce = nonce,
                sessionToken = sessionToken,
                createdAtNanos = nowNanos
            )

            return PacketAction.PromptUser(
                pcName = displayPcName,
                pcAddress = senderAddress,
                pcPort = senderPort,
                nonce = nonce,
                sessionToken = sessionToken
            )
        }
    }

    private fun handlePing(
        msg: String,
        senderAddress: InetAddress,
        senderPort: Int
    ): PacketAction {
        val parts = msg.split("|")
        if (parts.size != 4 || parts[0] != "PHONEMIRROR_PING") return PacketAction.Ignore

        val sessionToken = parts[1]
        val nonce = parts[2]
        val sig = parts[3]

        if (!LanCrypto.isValidHex16(sessionToken) || !LanCrypto.isValidHex16(nonce)) {
            return PacketAction.Ignore
        }

        synchronized(lock) {
            if (authorizedPcIp != senderAddress || authorizedSessionToken != sessionToken) {
                return PacketAction.Ignore
            }
            val expectedSig = LanCrypto.hmacSha256Hex(currentPin, "PING|$sessionToken|$nonce")
            if (!LanCrypto.constantTimeHexEquals(sig, expectedSig)) {
                return PacketAction.Ignore
            }

            return if (isStreaming) {
                val respSig = LanCrypto.hmacSha256Hex(currentPin, "OK|$sessionToken|$nonce")
                PacketAction.Reply(
                    payload = "PHONEMIRROR_OK|$nonce|$respSig",
                    targetAddress = senderAddress,
                    targetPort = senderPort
                )
            } else {
                val respSig = LanCrypto.hmacSha256Hex(currentPin, "STOP|$sessionToken|$nonce")
                PacketAction.Reply(
                    payload = "PHONEMIRROR_STOP|$nonce|$respSig",
                    targetAddress = senderAddress,
                    targetPort = senderPort
                )
            }
        }
    }

    private fun handlePcStop(
        msg: String,
        senderAddress: InetAddress
    ): PacketAction {
        val parts = msg.split("|")
        if (parts.size != 4 || parts[0] != "PHONEMIRROR_PC_STOP") return PacketAction.Ignore

        val sessionToken = parts[1]
        val nonce = parts[2]
        val sig = parts[3]

        if (!LanCrypto.isValidHex16(sessionToken) || !LanCrypto.isValidHex16(nonce)) {
            return PacketAction.Ignore
        }

        synchronized(lock) {
            if (authorizedPcIp != senderAddress || authorizedSessionToken != sessionToken) {
                return PacketAction.Ignore
            }
            val expectedSig = LanCrypto.hmacSha256Hex(currentPin, "PC_STOP|$sessionToken|$nonce")
            if (!LanCrypto.constantTimeHexEquals(sig, expectedSig)) {
                return PacketAction.Ignore
            }

            val wasStreaming = isStreaming
            isStreaming = false
            connectedPcName = null
            authorizedPcIp = null
            authorizedSessionToken = null
            pendingRequest = null
            return PacketAction.SessionStopped(stateChanged = wasStreaming)
        }
    }

    fun respondToUserDecision(
        accepted: Boolean,
        pcName: String,
        pcAddress: InetAddress,
        pcPort: Int,
        nonce: String,
        sessionToken: String
    ): DecisionResult? = synchronized(lock) {
        val currentPending = expireStalePendingLocked() ?: return null
        if (currentPending.pcAddress != pcAddress || currentPending.sessionToken != sessionToken) {
            return null
        }

        val effectiveNonce = currentPending.nonce.ifEmpty { nonce }
        val effectivePort = if (currentPending.pcPort > 0) currentPending.pcPort else pcPort
        val safePcName = LanCrypto.sanitizeField(pcName, fallback = currentPending.pcName)
        pendingRequest = null

        return if (accepted) {
            isStreaming = true
            connectedPcName = safePcName
            authorizedPcIp = pcAddress
            authorizedSessionToken = sessionToken
            rejectedTokens.remove(pcAddress to sessionToken)
            val respSig = LanCrypto.hmacSha256Hex(currentPin, "ACCEPT|$effectiveNonce|$sessionToken")
            DecisionResult(
                replyPayload = "PHONEMIRROR_ACCEPT|$effectiveNonce|$respSig",
                targetAddress = pcAddress,
                targetPort = effectivePort,
                isStreaming = true,
                connectedPcName = safePcName
            )
        } else {
            val key = pcAddress to sessionToken
            if (!rejectedTokens.contains(key)) {
                while (rejectedTokens.size >= MAX_REJECTED_TOKENS) {
                    val oldest = rejectedTokens.iterator()
                    if (oldest.hasNext()) {
                        oldest.next()
                        oldest.remove()
                    } else {
                        break
                    }
                }
                rejectedTokens.add(key)
            }
            val respSig = LanCrypto.hmacSha256Hex(currentPin, "REJECT|$effectiveNonce|$sessionToken")
            DecisionResult(
                replyPayload = "PHONEMIRROR_REJECT|$effectiveNonce|$respSig",
                targetAddress = pcAddress,
                targetPort = effectivePort,
                isStreaming = isStreaming,
                connectedPcName = connectedPcName
            )
        }
    }

    fun stopFromPhone(
        deviceName: String,
        localWifiIp: String?,
        pcNotifyPort: Int = 45455
    ): PhoneStopPacket? = synchronized(lock) {
        val targetIp = authorizedPcIp
        val token = authorizedSessionToken
        val pin = currentPin

        isStreaming = false
        connectedPcName = null
        pendingRequest = null
        // Retain authorizedPcIp and authorizedSessionToken so a follow-up authenticated PING
        // from that PC still validates and receives a signed PHONEMIRROR_STOP reply.

        if (targetIp == null || token == null) {
            return null
        }

        val safeName = LanCrypto.sanitizeField(deviceName, fallback = "Android")
        val safeIp = LanCrypto.sanitizeField(localWifiIp ?: "0.0.0.0", fallback = "0.0.0.0")
        val nonce = LanCrypto.generateHex16(random)
        val sig = LanCrypto.hmacSha256Hex(pin, "STOP|$token|$nonce")
        return PhoneStopPacket(
            targetAddress = targetIp,
            targetPort = pcNotifyPort,
            payload = "PHONEMIRROR_STOP|$safeName|$safeIp|$nonce|$sig"
        )
    }
}
