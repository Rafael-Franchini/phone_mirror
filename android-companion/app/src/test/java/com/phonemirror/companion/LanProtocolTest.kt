package com.phonemirror.companion

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.net.InetAddress
import java.security.SecureRandom
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

class LanProtocolTest {

    private fun ip(addr: String): InetAddress = InetAddress.getByName(addr)

    private fun fixedHex(ch: Char): String = ch.toString().repeat(32)

    private fun signRequest(pin: String, pcName: String, nonce: String, token: String): String {
        return LanCrypto.hmacSha256Hex(pin, "REQ|$pcName|$nonce|$token")
    }

    @Test
    fun hmacSha256_matchesKnownRfc4231TestVector() {
        // RFC 4231 Test Case 2: Key = "Jefe", Data = "what do ya want for nothing?"
        val digest = LanCrypto.hmacSha256Hex("Jefe", "what do ya want for nothing?")
        assertEquals(
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843",
            digest
        )
        assertTrue(LanCrypto.isValidSha256Hex(digest))
    }

    @Test
    fun constantTimeHexEquals_validatesCanonicalLowercaseHexAndDetectsTamper() {
        val valid = LanCrypto.hmacSha256Hex("482910", "REQ|GamingPC|${fixedHex('a')}|${fixedHex('b')}")
        assertTrue(LanCrypto.constantTimeHexEquals(valid, valid))

        // Uppercase rejected
        assertFalse(LanCrypto.constantTimeHexEquals(valid, valid.uppercase()))
        assertFalse(LanCrypto.constantTimeHexEquals(valid.uppercase(), valid))

        // Length mismatch rejected
        assertFalse(LanCrypto.constantTimeHexEquals(valid, valid.dropLast(1)))
        assertFalse(LanCrypto.constantTimeHexEquals("", ""))

        // Single-character tamper rejected
        val flippedLast = if (valid.last() == '0') '1' else '0'
        val tampered = valid.dropLast(1) + flippedLast
        assertFalse(LanCrypto.constantTimeHexEquals(valid, tampered))
    }

    @Test
    fun pinGeneration_preservesSixDigitsWithLeadingZerosAndRegenerateInvalidatesSession() {
        val zeroSeededRandom = object : SecureRandom() {
            override fun nextInt(bound: Int): Int = 42 // Should format as "000042"
        }
        val engine = LanSessionEngine(zeroSeededRandom)
        assertEquals("000042", engine.getPin())
        assertTrue(engine.getPin().matches(Regex("^\\d{6}$")))

        // Authorize a session using a normal engine
        val liveEngine = LanSessionEngine()
        val initialPin = liveEngine.getPin()
        assertTrue(initialPin.matches(Regex("^\\d{6}$")))

        val pcIp = ip("192.168.1.50")
        val nonce = fixedHex('1')
        val token = fixedHex('2')
        val sig = signRequest(initialPin, "MyPC", nonce, token)

        val prompt = liveEngine.handleIncomingPacket(
            "PHONEMIRROR_REQUEST_STREAM|MyPC|$nonce|$token|$sig",
            pcIp,
            51000,
            "Pixel",
            "192.168.1.10"
        )
        assertTrue(prompt is LanSessionEngine.PacketAction.PromptUser)
        val accepted = liveEngine.respondToUserDecision(true, "MyPC", pcIp, 51000, nonce, token)
        assertNotNull(accepted)
        assertTrue(liveEngine.getState().isStreaming)

        // Regenerating PIN invalidates active session and rejects old PIN requests
        val rotation = liveEngine.regeneratePin()
        assertTrue(rotation.stateChanged)
        assertTrue(rotation.newPin.matches(Regex("^\\d{6}$")))
        val snap = liveEngine.getState()
        assertFalse(snap.isStreaming)
        assertNull(snap.authorizedPcIp)
        assertNull(snap.authorizedSessionToken)

        val retryWithOldPin = liveEngine.handleIncomingPacket(
            "PHONEMIRROR_REQUEST_STREAM|MyPC|${fixedHex('3')}|$token|${signRequest(initialPin, "MyPC", fixedHex('3'), token)}",
            pcIp,
            51001,
            "Pixel",
            "192.168.1.10"
        )
        // If RNG happened to generate same PIN (1 in 10^6), guard only if newPin != initialPin
        if (rotation.newPin != initialPin) {
            assertTrue(retryWithOldPin is LanSessionEngine.PacketAction.Reply)
            val reply = retryWithOldPin as LanSessionEngine.PacketAction.Reply
            assertEquals("PHONEMIRROR_AUTH_FAILED|${fixedHex('3')}", reply.payload)
        }
    }

    @Test
    fun requestStream_validPinPromptsAndAcceptBindsIpAndSessionToken() {
        val engine = LanSessionEngine()
        val pin = engine.getPin()
        val pcIp = ip("192.168.1.25")
        val nonce = fixedHex('a')
        val token = fixedHex('b')
        val sig = signRequest(pin, "Desktop-Win11", nonce, token)

        val action = engine.handleIncomingPacket(
            "PHONEMIRROR_REQUEST_STREAM|Desktop-Win11|$nonce|$token|$sig",
            pcIp,
            54321,
            "Galaxy S24",
            "192.168.1.99"
        )
        assertTrue(action is LanSessionEngine.PacketAction.PromptUser)
        val prompt = action as LanSessionEngine.PacketAction.PromptUser
        assertEquals("Desktop-Win11", prompt.pcName)
        assertEquals(pcIp, prompt.pcAddress)
        assertEquals(54321, prompt.pcPort)
        assertEquals(nonce, prompt.nonce)
        assertEquals(token, prompt.sessionToken)

        // Still not streaming before user accepts
        assertFalse(engine.getState().isStreaming)

        val result = engine.respondToUserDecision(true, prompt.pcName, pcIp, 54321, nonce, token)
        assertNotNull(result)
        result!!
        assertTrue(result.isStreaming)
        assertEquals("Desktop-Win11", result.connectedPcName)

        val expectedRespSig = LanCrypto.hmacSha256Hex(pin, "ACCEPT|$nonce|$token")
        assertEquals("PHONEMIRROR_ACCEPT|$nonce|$expectedRespSig", result.replyPayload)
        assertEquals(pcIp, result.targetAddress)
        assertEquals(54321, result.targetPort)

        val snap = engine.getState()
        assertTrue(snap.isStreaming)
        assertEquals(pcIp, snap.authorizedPcIp)
        assertEquals(token, snap.authorizedSessionToken)
    }

    @Test
    fun requestStream_autoAcceptsOnlyMatchingStreamingIpAndSessionToken() {
        val engine = LanSessionEngine()
        val pin = engine.getPin()
        val pcIp = ip("192.168.1.25")
        val token1 = fixedHex('1')
        val nonce1 = fixedHex('a')

        engine.handleIncomingPacket(
            "PHONEMIRROR_REQUEST_STREAM|PC1|$nonce1|$token1|${signRequest(pin, "PC1", nonce1, token1)}",
            pcIp,
            40001,
            "Phone",
            "192.168.1.2"
        )
        engine.respondToUserDecision(true, "PC1", pcIp, 40001, nonce1, token1)

        // Same IP + same session_token while streaming -> auto-accept
        val nonce2 = fixedHex('c')
        val sameClientRetry = engine.handleIncomingPacket(
            "PHONEMIRROR_REQUEST_STREAM|PC1|$nonce2|$token1|${signRequest(pin, "PC1", nonce2, token1)}",
            pcIp,
            40002,
            "Phone",
            "192.168.1.2"
        )
        assertTrue(sameClientRetry is LanSessionEngine.PacketAction.Reply)
        val expectedAccept = "PHONEMIRROR_ACCEPT|$nonce2|${LanCrypto.hmacSha256Hex(pin, "ACCEPT|$nonce2|$token1")}"
        assertEquals(expectedAccept, (sameClientRetry as LanSessionEngine.PacketAction.Reply).payload)

        // Different IP with same token -> MUST NOT auto-accept (prompts user)
        val otherIp = ip("192.168.1.77")
        val nonce3 = fixedHex('d')
        val diffIpAction = engine.handleIncomingPacket(
            "PHONEMIRROR_REQUEST_STREAM|Attacker|$nonce3|$token1|${signRequest(pin, "Attacker", nonce3, token1)}",
            otherIp,
            40003,
            "Phone",
            "192.168.1.2"
        )
        assertTrue(diffIpAction is LanSessionEngine.PacketAction.PromptUser)
        // Clear pending prompt before next check
        engine.cancelPendingRequest(otherIp, token1)

        // Same IP with different session_token -> MUST NOT auto-accept (prompts user)
        val token2 = fixedHex('2')
        val nonce4 = fixedHex('e')
        val diffTokenAction = engine.handleIncomingPacket(
            "PHONEMIRROR_REQUEST_STREAM|PC1|$nonce4|$token2|${signRequest(pin, "PC1", nonce4, token2)}",
            pcIp,
            40004,
            "Phone",
            "192.168.1.2"
        )
        assertTrue(diffTokenAction is LanSessionEngine.PacketAction.PromptUser)
    }

    @Test
    fun requestStream_invalidHmacOrMalformedReturnsAuthFailedWithoutDialogOrStateChange() {
        val engine = LanSessionEngine()
        val pin = engine.getPin()
        val wrongPin = if (pin == "000000") "999999" else "000000"
        val pcIp = ip("192.168.1.40")
        val nonce = fixedHex('f')
        val token = fixedHex('9')

        val badSig = signRequest(wrongPin, "RoguePC", nonce, token)
        val action = engine.handleIncomingPacket(
            "PHONEMIRROR_REQUEST_STREAM|RoguePC|$nonce|$token|$badSig",
            pcIp,
            55500,
            "Phone",
            "192.168.1.2"
        )
        assertTrue(action is LanSessionEngine.PacketAction.Reply)
        assertEquals("PHONEMIRROR_AUTH_FAILED|$nonce", (action as LanSessionEngine.PacketAction.Reply).payload)
        assertFalse(engine.getState().isStreaming)
        assertNull(engine.getState().authorizedPcIp)

        // Legacy unauthenticated 2-field packet is also rejected
        val legacyAction = engine.handleIncomingPacket(
            "PHONEMIRROR_REQUEST_STREAM|LegacyPC",
            pcIp,
            55501,
            "Phone",
            "192.168.1.2"
        )
        assertTrue(legacyAction is LanSessionEngine.PacketAction.Reply)
        assertTrue((legacyAction as LanSessionEngine.PacketAction.Reply).payload.startsWith("PHONEMIRROR_AUTH_FAILED|"))
        assertFalse(engine.getState().isStreaming)
    }

    @Test
    fun ping_returnsSignedOkWhenStreamingAndSignedStopAfterPhoneStopAndRejectsSpoof() {
        val engine = LanSessionEngine()
        val pin = engine.getPin()
        val pcIp = ip("192.168.1.30")
        val attackerIp = ip("192.168.1.99")
        val token = fixedHex('4')
        val reqNonce = fixedHex('5')

        engine.handleIncomingPacket(
            "PHONEMIRROR_REQUEST_STREAM|PC|$reqNonce|$token|${signRequest(pin, "PC", reqNonce, token)}",
            pcIp,
            45000,
            "Phone",
            "192.168.1.2"
        )
        engine.respondToUserDecision(true, "PC", pcIp, 45000, reqNonce, token)

        // Valid PING while streaming -> PHONEMIRROR_OK
        val pingNonce1 = fixedHex('6')
        val pingSig1 = LanCrypto.hmacSha256Hex(pin, "PING|$token|$pingNonce1")
        val okAction = engine.handleIncomingPacket(
            "PHONEMIRROR_PING|$token|$pingNonce1|$pingSig1",
            pcIp,
            45001,
            "Phone",
            "192.168.1.2"
        )
        assertTrue(okAction is LanSessionEngine.PacketAction.Reply)
        val expectedOkSig = LanCrypto.hmacSha256Hex(pin, "OK|$token|$pingNonce1")
        assertEquals("PHONEMIRROR_OK|$pingNonce1|$expectedOkSig", (okAction as LanSessionEngine.PacketAction.Reply).payload)

        // Spoofed IP -> ignored
        val spoofIpAction = engine.handleIncomingPacket(
            "PHONEMIRROR_PING|$token|$pingNonce1|$pingSig1",
            attackerIp,
            45002,
            "Phone",
            "192.168.1.2"
        )
        assertTrue(spoofIpAction is LanSessionEngine.PacketAction.Ignore)

        // Wrong session_token -> ignored
        val wrongToken = fixedHex('7')
        val wrongTokenSig = LanCrypto.hmacSha256Hex(pin, "PING|$wrongToken|$pingNonce1")
        assertTrue(
            engine.handleIncomingPacket(
                "PHONEMIRROR_PING|$wrongToken|$pingNonce1|$wrongTokenSig",
                pcIp,
                45003,
                "Phone",
                "192.168.1.2"
            ) is LanSessionEngine.PacketAction.Ignore
        )

        // Bad HMAC -> ignored
        assertTrue(
            engine.handleIncomingPacket(
                "PHONEMIRROR_PING|$token|$pingNonce1|${fixedHex('0')}${fixedHex('0')}",
                pcIp,
                45004,
                "Phone",
                "192.168.1.2"
            ) is LanSessionEngine.PacketAction.Ignore
        )

        // Stop from phone -> subsequent valid PING returns signed PHONEMIRROR_STOP
        val stopPkt = engine.stopFromPhone("Phone", "192.168.1.2")
        assertNotNull(stopPkt)
        assertFalse(engine.getState().isStreaming)

        val pingNonce2 = fixedHex('8')
        val pingSig2 = LanCrypto.hmacSha256Hex(pin, "PING|$token|$pingNonce2")
        val stopReply = engine.handleIncomingPacket(
            "PHONEMIRROR_PING|$token|$pingNonce2|$pingSig2",
            pcIp,
            45005,
            "Phone",
            "192.168.1.2"
        )
        assertTrue(stopReply is LanSessionEngine.PacketAction.Reply)
        val expectedStopSig = LanCrypto.hmacSha256Hex(pin, "STOP|$token|$pingNonce2")
        assertEquals("PHONEMIRROR_STOP|$pingNonce2|$expectedStopSig", (stopReply as LanSessionEngine.PacketAction.Reply).payload)
    }

    @Test
    fun pcStop_rejectsSpoofedOrInvalidAndClearsOnAuthorizedPacket() {
        val engine = LanSessionEngine()
        val pin = engine.getPin()
        val pcIp = ip("192.168.1.60")
        val token = fixedHex('a')
        val reqNonce = fixedHex('b')

        engine.handleIncomingPacket(
            "PHONEMIRROR_REQUEST_STREAM|PC|$reqNonce|$token|${signRequest(pin, "PC", reqNonce, token)}",
            pcIp,
            46000,
            "Phone",
            "192.168.1.2"
        )
        engine.respondToUserDecision(true, "PC", pcIp, 46000, reqNonce, token)
        assertTrue(engine.getState().isStreaming)

        val stopNonce = fixedHex('c')
        val validSig = LanCrypto.hmacSha256Hex(pin, "PC_STOP|$token|$stopNonce")

        // Spoofed IP leaves session active
        val spoofStop = engine.handleIncomingPacket(
            "PHONEMIRROR_PC_STOP|$token|$stopNonce|$validSig",
            ip("192.168.1.99"),
            46001,
            "Phone",
            "192.168.1.2"
        )
        assertTrue(spoofStop is LanSessionEngine.PacketAction.Ignore)
        assertTrue(engine.getState().isStreaming)

        // Wrong token leaves session active
        val badToken = fixedHex('d')
        val badTokenSig = LanCrypto.hmacSha256Hex(pin, "PC_STOP|$badToken|$stopNonce")
        assertTrue(
            engine.handleIncomingPacket(
                "PHONEMIRROR_PC_STOP|$badToken|$stopNonce|$badTokenSig",
                pcIp,
                46002,
                "Phone",
                "192.168.1.2"
            ) is LanSessionEngine.PacketAction.Ignore
        )
        assertTrue(engine.getState().isStreaming)

        // Bad HMAC leaves session active
        assertTrue(
            engine.handleIncomingPacket(
                "PHONEMIRROR_PC_STOP|$token|$stopNonce|${"0".repeat(64)}",
                pcIp,
                46003,
                "Phone",
                "192.168.1.2"
            ) is LanSessionEngine.PacketAction.Ignore
        )
        assertTrue(engine.getState().isStreaming)

        // Valid authorized PC_STOP clears session completely
        val validStop = engine.handleIncomingPacket(
            "PHONEMIRROR_PC_STOP|$token|$stopNonce|$validSig",
            pcIp,
            46004,
            "Phone",
            "192.168.1.2"
        )
        assertTrue(validStop is LanSessionEngine.PacketAction.SessionStopped)
        assertTrue((validStop as LanSessionEngine.PacketAction.SessionStopped).stateChanged)
        val snap = engine.getState()
        assertFalse(snap.isStreaming)
        assertNull(snap.authorizedPcIp)
        assertNull(snap.authorizedSessionToken)
    }

    @Test
    fun stopFromPhone_targetsAuthorizedPcIp45455NeverBroadcastWithValidHmac() {
        val engine = LanSessionEngine()
        assertNull(engine.stopFromPhone("My|Phone\r\n", "192.168.1.2"))

        val pin = engine.getPin()
        val pcIp = ip("192.168.1.88")
        val token = fixedHex('e')
        val reqNonce = fixedHex('f')

        engine.handleIncomingPacket(
            "PHONEMIRROR_REQUEST_STREAM|PC|$reqNonce|$token|${signRequest(pin, "PC", reqNonce, token)}",
            pcIp,
            47000,
            "My|Phone\r\n",
            "192.168.1.2"
        )
        engine.respondToUserDecision(true, "PC", pcIp, 47000, reqNonce, token)

        val stopPkt = engine.stopFromPhone("My|Phone\r\n", "192.168.1.2")
        assertNotNull(stopPkt)
        stopPkt!!

        assertEquals(pcIp, stopPkt.targetAddress)
        assertNotEquals(ip("255.255.255.255"), stopPkt.targetAddress)
        assertEquals(45455, stopPkt.targetPort)

        val parts = stopPkt.payload.split("|")
        assertEquals(5, parts.size)
        assertEquals("PHONEMIRROR_STOP", parts[0])
        assertEquals("MyPhone", parts[1])
        assertEquals("192.168.1.2", parts[2])
        assertTrue(LanCrypto.isValidHex16(parts[3]))
        val expectedSig = LanCrypto.hmacSha256Hex(pin, "STOP|$token|${parts[3]}")
        assertTrue(LanCrypto.constantTimeHexEquals(parts[4], expectedSig))
    }

    @Test
    fun sanitizationAndDiscoveryFormatAndRetryRejectionBehavior() {
        assertEquals("Pixel 8 Pro", LanCrypto.sanitizeField("Pixel| 8\r\n Pro|", "Android"))
        assertEquals("Android", LanCrypto.sanitizeField("|\r\n|", "Android"))

        val engine = LanSessionEngine()
        val pin = engine.getPin()
        val pcIp = ip("192.168.1.12")

        // Discovery sanitization
        val discoverAction = engine.handleIncomingPacket(
            "PHONEMIRROR_DISCOVER",
            pcIp,
            48000,
            "Galaxy|S24\r\n",
            "192.168.1.10"
        )
        assertTrue(discoverAction is LanSessionEngine.PacketAction.DiscoveryReply)
        assertEquals(
            "PHONEMIRROR_HERE|GalaxyS24|192.168.1.10|5555",
            (discoverAction as LanSessionEngine.PacketAction.DiscoveryReply).payload
        )

        // Reject pc_name containing \r or \n even if signed
        val nlNonce = fixedHex('1')
        val nlToken = fixedHex('2')
        val nlPcName = "Evil\nPC"
        val nlSig = signRequest(pin, nlPcName, nlNonce, nlToken)
        val nlAction = engine.handleIncomingPacket(
            "PHONEMIRROR_REQUEST_STREAM|$nlPcName|$nlNonce|$nlToken|$nlSig",
            pcIp,
            48001,
            "Phone",
            "192.168.1.10"
        )
        assertTrue(nlAction is LanSessionEngine.PacketAction.Reply)
        assertEquals("PHONEMIRROR_AUTH_FAILED|$nlNonce", (nlAction as LanSessionEngine.PacketAction.Reply).payload)

        // Retry while dialog open does not emit duplicate prompt; user reject suppresses further prompt for same token
        val n1 = fixedHex('3')
        val n2 = fixedHex('4')
        val tok = fixedHex('5')
        assertTrue(
            engine.handleIncomingPacket(
                "PHONEMIRROR_REQUEST_STREAM|PC|$n1|$tok|${signRequest(pin, "PC", n1, tok)}",
                pcIp,
                48002,
                "Phone",
                "192.168.1.10"
            ) is LanSessionEngine.PacketAction.PromptUser
        )
        assertTrue(
            engine.handleIncomingPacket(
                "PHONEMIRROR_REQUEST_STREAM|PC|$n2|$tok|${signRequest(pin, "PC", n2, tok)}",
                pcIp,
                48003,
                "Phone",
                "192.168.1.10"
            ) is LanSessionEngine.PacketAction.Ignore
        )

        val rejected = engine.respondToUserDecision(false, "PC", pcIp, 48002, n1, tok)
        assertNotNull(rejected)
        // Uses latest retry nonce (n2) and port (48003)
        assertEquals(48003, rejected!!.targetPort)
        assertEquals(
            "PHONEMIRROR_REJECT|$n2|${LanCrypto.hmacSha256Hex(pin, "REJECT|$n2|$tok")}",
            rejected.replyPayload
        )

        // Immediate retry with same session_token gets REJECT without reopening prompt
        val n3 = fixedHex('6')
        val suppressed = engine.handleIncomingPacket(
            "PHONEMIRROR_REQUEST_STREAM|PC|$n3|$tok|${signRequest(pin, "PC", n3, tok)}",
            pcIp,
            48004,
            "Phone",
            "192.168.1.10"
        )
        assertTrue(suppressed is LanSessionEngine.PacketAction.Reply)
        assertTrue((suppressed as LanSessionEngine.PacketAction.Reply).payload.startsWith("PHONEMIRROR_REJECT|$n3|"))
    }

    @Test
    fun concurrentSessionOperations_remainThreadSafe() {
        val engine = LanSessionEngine()
        val pool = Executors.newFixedThreadPool(4)
        val latch = CountDownLatch(40)
        val pcIp = ip("192.168.1.44")

        for (i in 0 until 40) {
            pool.submit {
                try {
                    val pin = engine.getPin()
                    val nonce = LanCrypto.generateHex16()
                    val token = LanCrypto.generateHex16()
                    val sig = signRequest(pin, "PC-$i", nonce, token)
                    engine.handleIncomingPacket(
                        "PHONEMIRROR_REQUEST_STREAM|PC-$i|$nonce|$token|$sig",
                        pcIp,
                        50000 + i,
                        "Phone",
                        "192.168.1.10"
                    )
                    if (i % 7 == 0) {
                        engine.regeneratePin()
                    }
                    if (i % 5 == 0) {
                        engine.stopFromPhone("Phone", "192.168.1.10")
                    }
                } finally {
                    latch.countDown()
                }
            }
        }

        assertTrue(latch.await(10, TimeUnit.SECONDS))
        pool.shutdownNow()
        assertTrue(engine.getPin().matches(Regex("^\\d{6}$")))
    }

    @Test
    fun rejectingSecondaryRequest_preservesActiveStreamingSession() {
        val engine = LanSessionEngine()
        val pin = engine.getPin()
        val pcAIp = ip("192.168.1.10")
        val pcBIp = ip("192.168.1.20")
        val tokA = fixedHex('a')
        val nonceA = fixedHex('1')
        val tokB = fixedHex('b')
        val nonceB = fixedHex('2')

        // Establish active stream for PC A
        assertTrue(
            engine.handleIncomingPacket(
                "PHONEMIRROR_REQUEST_STREAM|PC-A|$nonceA|$tokA|${signRequest(pin, "PC-A", nonceA, tokA)}",
                pcAIp,
                50001,
                "Phone",
                "192.168.1.2"
            ) is LanSessionEngine.PacketAction.PromptUser
        )
        val acceptA = engine.respondToUserDecision(true, "PC-A", pcAIp, 50001, nonceA, tokA)
        assertNotNull(acceptA)
        assertTrue(acceptA!!.isStreaming)

        // PC B sends valid-PIN stream request while PC A is streaming
        val promptB = engine.handleIncomingPacket(
            "PHONEMIRROR_REQUEST_STREAM|PC-B|$nonceB|$tokB|${signRequest(pin, "PC-B", nonceB, tokB)}",
            pcBIp,
            50002,
            "Phone",
            "192.168.1.2"
        )
        assertTrue(promptB is LanSessionEngine.PacketAction.PromptUser)

        // Reject PC B: PC A's active stream MUST remain intact
        val rejectB = engine.respondToUserDecision(false, "PC-B", pcBIp, 50002, nonceB, tokB)
        assertNotNull(rejectB)
        rejectB!!
        assertEquals(
            "PHONEMIRROR_REJECT|$nonceB|${LanCrypto.hmacSha256Hex(pin, "REJECT|$nonceB|$tokB")}",
            rejectB.replyPayload
        )
        assertTrue(rejectB.isStreaming)
        assertEquals("PC-A", rejectB.connectedPcName)

        val snap = engine.getState()
        assertTrue(snap.isStreaming)
        assertEquals("PC-A", snap.connectedPcName)
        assertEquals(pcAIp, snap.authorizedPcIp)
        assertEquals(tokA, snap.authorizedSessionToken)

        // PC A keepalive PING still gets PHONEMIRROR_OK
        val pingNonce = fixedHex('3')
        val pingSig = LanCrypto.hmacSha256Hex(pin, "PING|$tokA|$pingNonce")
        val pingReply = engine.handleIncomingPacket(
            "PHONEMIRROR_PING|$tokA|$pingNonce|$pingSig",
            pcAIp,
            50003,
            "Phone",
            "192.168.1.2"
        )
        assertTrue(pingReply is LanSessionEngine.PacketAction.Reply)
        val expectedOkSig = LanCrypto.hmacSha256Hex(pin, "OK|$tokA|$pingNonce")
        assertEquals("PHONEMIRROR_OK|$pingNonce|$expectedOkSig", (pingReply as LanSessionEngine.PacketAction.Reply).payload)
    }

    @Test
    fun pendingRequest_expiresAfter30sTtlAndAllowsNewToken() {
        var nowNanos = 1_000_000_000L
        val engine = LanSessionEngine(nanoTimeProvider = { nowNanos })
        val pin = engine.getPin()
        val pcIp = ip("192.168.1.33")
        val tok1 = fixedHex('1')
        val tok2 = fixedHex('2')
        val n1 = fixedHex('a')
        val n2 = fixedHex('b')
        val n3 = fixedHex('c')

        val firstPrompt = engine.handleIncomingPacket(
            "PHONEMIRROR_REQUEST_STREAM|PC1|$n1|$tok1|${signRequest(pin, "PC1", n1, tok1)}",
            pcIp,
            51001,
            "Phone",
            "192.168.1.2"
        )
        assertTrue(firstPrompt is LanSessionEngine.PacketAction.PromptUser)
        assertTrue(engine.hasPendingRequest(pcIp, tok1))

        // At +20s, different token is ignored, and same token refreshes TTL
        nowNanos += 20_000_000_000L
        assertTrue(
            engine.handleIncomingPacket(
                "PHONEMIRROR_REQUEST_STREAM|PC1|$n2|$tok2|${signRequest(pin, "PC1", n2, tok2)}",
                pcIp,
                51002,
                "Phone",
                "192.168.1.2"
            ) is LanSessionEngine.PacketAction.Ignore
        )
        assertTrue(
            engine.handleIncomingPacket(
                "PHONEMIRROR_REQUEST_STREAM|PC1|$n2|$tok1|${signRequest(pin, "PC1", n2, tok1)}",
                pcIp,
                51003,
                "Phone",
                "192.168.1.2"
            ) is LanSessionEngine.PacketAction.Ignore
        )

        // At +29s after refresh, tok1 is still pending and tok2 is still ignored
        nowNanos += 29_000_000_000L
        assertTrue(engine.hasPendingRequest(pcIp, tok1))
        assertTrue(
            engine.handleIncomingPacket(
                "PHONEMIRROR_REQUEST_STREAM|PC1|$n2|$tok2|${signRequest(pin, "PC1", n2, tok2)}",
                pcIp,
                51004,
                "Phone",
                "192.168.1.2"
            ) is LanSessionEngine.PacketAction.Ignore
        )

        // At +30s after refresh, tok1 expires and tok2 triggers PromptUser
        nowNanos += 1_000_000_000L
        assertFalse(engine.hasPendingRequest(pcIp, tok1))
        assertNull(engine.respondToUserDecision(true, "PC1", pcIp, 51003, n2, tok1))

        val secondPrompt = engine.handleIncomingPacket(
            "PHONEMIRROR_REQUEST_STREAM|PC1|$n3|$tok2|${signRequest(pin, "PC1", n3, tok2)}",
            pcIp,
            51005,
            "Phone",
            "192.168.1.2"
        )
        assertTrue(secondPrompt is LanSessionEngine.PacketAction.PromptUser)
        assertTrue(engine.hasPendingRequest(pcIp, tok2))
    }

    @Test
    fun hasPendingAndCancelAndFifoRejectedTokensEviction() {
        val engine = LanSessionEngine()
        val pin = engine.getPin()
        val pcIp = ip("192.168.1.55")
        val otherIp = ip("192.168.1.56")

        fun tokenFor(index: Int): String = String.format(java.util.Locale.US, "%032x", index + 1)

        // hasPendingRequest / cancelPendingRequest / cancelPendingRequestByIp
        val probeTok = tokenFor(99)
        val probeNonce = fixedHex('f')
        assertFalse(engine.hasPendingRequest(pcIp, probeTok))
        assertTrue(
            engine.handleIncomingPacket(
                "PHONEMIRROR_REQUEST_STREAM|PC|$probeNonce|$probeTok|${signRequest(pin, "PC", probeNonce, probeTok)}",
                pcIp,
                52000,
                "Phone",
                "192.168.1.2"
            ) is LanSessionEngine.PacketAction.PromptUser
        )
        assertTrue(engine.hasPendingRequest(pcIp, probeTok))
        assertFalse(engine.hasPendingRequest(otherIp, probeTok))
        assertFalse(engine.hasPendingRequest(pcIp, tokenFor(100)))

        engine.cancelPendingRequestByIp("192.168.1.55", probeTok)
        assertFalse(engine.hasPendingRequest(pcIp, probeTok))

        // Reject 32 distinct tokens (t0..t31), then reject t32 -> t0 evicted FIFO, t1 & t32 retained
        for (i in 0..32) {
            val tok = tokenFor(i)
            val nonce = fixedHex('a')
            val prompt = engine.handleIncomingPacket(
                "PHONEMIRROR_REQUEST_STREAM|PC|$nonce|$tok|${signRequest(pin, "PC", nonce, tok)}",
                pcIp,
                52100 + i,
                "Phone",
                "192.168.1.2"
            )
            assertTrue(prompt is LanSessionEngine.PacketAction.PromptUser)
            val res = engine.respondToUserDecision(false, "PC", pcIp, 52100 + i, nonce, tok)
            assertNotNull(res)
        }

        // t0 was evicted -> prompts user again
        val t0 = tokenFor(0)
        val n0 = fixedHex('b')
        val t0Retry = engine.handleIncomingPacket(
            "PHONEMIRROR_REQUEST_STREAM|PC|$n0|$t0|${signRequest(pin, "PC", n0, t0)}",
            pcIp,
            52200,
            "Phone",
            "192.168.1.2"
        )
        assertTrue(t0Retry is LanSessionEngine.PacketAction.PromptUser)
        engine.cancelPendingRequest(pcIp, t0)

        // t1 and t32 are still in rejectedTokens -> immediately return PHONEMIRROR_REJECT
        for (idx in listOf(1, 32)) {
            val tok = tokenFor(idx)
            val n = fixedHex('c')
            val retry = engine.handleIncomingPacket(
                "PHONEMIRROR_REQUEST_STREAM|PC|$n|$tok|${signRequest(pin, "PC", n, tok)}",
                pcIp,
                52210 + idx,
                "Phone",
                "192.168.1.2"
            )
            assertTrue(retry is LanSessionEngine.PacketAction.Reply)
            assertTrue((retry as LanSessionEngine.PacketAction.Reply).payload.startsWith("PHONEMIRROR_REJECT|$n|"))
        }
    }

    @Test
    fun exactCommandPrefixMatching_ignoresFakeCommandPrefixes() {
        val engine = LanSessionEngine()
        val pcIp = ip("192.168.1.70")
        val fakeSig = "0".repeat(64)

        val fakeReq = engine.handleIncomingPacket(
            "PHONEMIRROR_REQUEST_STREAM_FAKE|PC|${fixedHex('1')}|${fixedHex('2')}|$fakeSig",
            pcIp,
            53000,
            "Phone",
            "192.168.1.2"
        )
        assertTrue(fakeReq is LanSessionEngine.PacketAction.Ignore)

        val fakePing = engine.handleIncomingPacket(
            "PHONEMIRROR_PING_FAKE|${fixedHex('1')}|${fixedHex('2')}|$fakeSig",
            pcIp,
            53001,
            "Phone",
            "192.168.1.2"
        )
        assertTrue(fakePing is LanSessionEngine.PacketAction.Ignore)

        val fakeStop = engine.handleIncomingPacket(
            "PHONEMIRROR_PC_STOP_FAKE|${fixedHex('1')}|${fixedHex('2')}|$fakeSig",
            pcIp,
            53002,
            "Phone",
            "192.168.1.2"
        )
        assertTrue(fakeStop is LanSessionEngine.PacketAction.Ignore)
    }
}
