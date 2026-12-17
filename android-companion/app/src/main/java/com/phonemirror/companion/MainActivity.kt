package com.phonemirror.companion

import android.app.Dialog
import android.content.Intent
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import android.view.Gravity
import android.view.View
import android.view.Window
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import java.net.InetAddress

class MainActivity : AppCompatActivity() {

    private lateinit var statusBadge: TextView
    private lateinit var pinValueText: TextView
    private lateinit var btnStart: Button
    private lateinit var tabConnectBtn: Button
    private lateinit var tabAboutBtn: Button
    private lateinit var connectionView: LinearLayout
    private lateinit var aboutView: LinearLayout
    private var requestDialog: Dialog? = null
    private var pendingDialogKey: Pair<InetAddress, String>? = null

    companion object {
        const val GITHUB_URL = "https://github.com/Rafael-Franchini"
        const val LINKEDIN_URL = "https://www.linkedin.com/in/rafael-franchini-37b0a21a4/"
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val rootScroll = ScrollView(this).apply {
            setBackgroundColor(ContextCompat.getColor(this@MainActivity, R.color.ios_bg))
            isFillViewport = true
        }

        val container = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(48, 80, 48, 64)
        }
        rootScroll.addView(container)

        // Header estilo iOS (Large Title)
        val title = TextView(this).apply {
            text = "PhoneMirror"
            textSize = 34f
            typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
            setTextColor(ContextCompat.getColor(this@MainActivity, R.color.ios_text_primary))
            setPadding(8, 0, 0, 6)
        }
        container.addView(title)

        val subtitle = TextView(this).apply {
            text = "Espelhamento de Tela & Controle para Jogos"
            textSize = 15f
            setTextColor(ContextCompat.getColor(this@MainActivity, R.color.ios_text_secondary))
            setPadding(8, 0, 0, 28)
        }
        container.addView(subtitle)

        // Seletor de Abas estilo Segmented Control (Conexão | Sobre)
        val segmentedBar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            background = GradientDrawable().apply {
                shape = GradientDrawable.RECTANGLE
                cornerRadius = dp(12).toFloat()
                setColor(Color.parseColor("#242426"))
            }
            setPadding(dp(4), dp(4), dp(4), dp(4))
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply {
                setMargins(0, 0, 0, dp(20))
            }
        }

        tabConnectBtn = Button(this).apply {
            text = "📱 Conexão"
            textSize = 14f
            typeface = Typeface.DEFAULT_BOLD
            isAllCaps = false
            layoutParams = LinearLayout.LayoutParams(0, dp(38), 1f)
            setOnClickListener { switchTab(isAbout = false) }
        }
        tabAboutBtn = Button(this).apply {
            text = "ℹ️ Sobre"
            textSize = 14f
            typeface = Typeface.DEFAULT_BOLD
            isAllCaps = false
            layoutParams = LinearLayout.LayoutParams(0, dp(38), 1f)
            setOnClickListener { switchTab(isAbout = true) }
        }
        segmentedBar.addView(tabConnectBtn)
        segmentedBar.addView(tabAboutBtn)
        container.addView(segmentedBar)

        // ==================== ABA 1: CONEXÃO ====================
        connectionView = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
        }

        val deviceName = DiscoveryEngine.getDeviceName(this)
        val hasWifi = DiscoveryEngine.getWifiIpAddress() != null
        DiscoveryEngine.start(this)

        val statusCard = createIosCard().apply {
            addView(createSectionHeader("IDENTIFICAÇÃO DO APARELHO"))

            val statusRow = LinearLayout(this@MainActivity).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(0, 8, 0, 16)
            }

            statusBadge = TextView(this@MainActivity).apply {
                text = if (hasWifi) "● Visível para o PC no Wi-Fi" else "● Conecte-se ao Wi-Fi"
                textSize = 17f
                typeface = Typeface.DEFAULT_BOLD
                setTextColor(
                    ContextCompat.getColor(
                        this@MainActivity,
                        if (hasWifi) R.color.ios_green else R.color.ios_blue
                    )
                )
            }
            statusRow.addView(statusBadge)
            addView(statusRow)

            addView(createDivider())
            addView(createKeyValueRow("Nome do Aparelho", deviceName))
            addView(createDivider())
            addView(createKeyValueRow("Conexão Wi-Fi", if (hasWifi) "Descoberta Automática" else "Aguardando Wi-Fi"))
            addView(createDivider())
            addView(createKeyValueRow("Protocolo", "ADB / scrcpy / UHID"))
        }
        connectionView.addView(statusCard)

        connectionView.addView(View(this).apply { layoutParams = LinearLayout.LayoutParams(1, 20) })

        val securityCard = createIosCard().apply {
            addView(createSectionHeader("PIN DE SEGURANÇA LAN"))

            pinValueText = TextView(this@MainActivity).apply {
                text = DiscoveryEngine.getPin()
                textSize = 30f
                typeface = Typeface.create(Typeface.MONOSPACE, Typeface.BOLD)
                letterSpacing = 0.25f
                gravity = Gravity.CENTER
                setTextColor(ContextCompat.getColor(this@MainActivity, R.color.ios_blue))
                setPadding(0, dp(4), 0, dp(6))
            }
            addView(pinValueText)

            val pinHint = TextView(this@MainActivity).apply {
                text = "Informe este PIN de 6 dígitos no PhoneMirror do PC para autenticar conexões Wi-Fi (HMAC-SHA256)."
                textSize = 12.5f
                gravity = Gravity.CENTER
                setTextColor(ContextCompat.getColor(this@MainActivity, R.color.ios_text_secondary))
                setPadding(0, 0, 0, dp(12))
            }
            addView(pinHint)

            val btnRegeneratePin = Button(this@MainActivity).apply {
                text = "🔄 Gerar Novo PIN"
                textSize = 14f
                typeface = Typeface.DEFAULT_BOLD
                setTextColor(ContextCompat.getColor(this@MainActivity, R.color.ios_blue))
                background = ContextCompat.getDrawable(this@MainActivity, R.drawable.bg_ios_button_secondary)
                isAllCaps = false
                layoutParams = LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    dp(44)
                )
                setOnClickListener {
                    val newPin = DiscoveryEngine.regeneratePin()
                    pinValueText.text = newPin
                    updateStreamingUi(DiscoveryEngine.isStreaming, DiscoveryEngine.connectedPcName)
                }
            }
            addView(btnRegeneratePin)
        }
        connectionView.addView(securityCard)

        connectionView.addView(View(this).apply { layoutParams = LinearLayout.LayoutParams(1, 20) })

        val actionCard = createIosCard().apply {
            addView(createSectionHeader("CONTROLE DE TRANSMISSÃO"))

            btnStart = Button(this@MainActivity).apply {
                text = "📡 Anunciar Aparelho no Wi-Fi"
                textSize = 16f
                typeface = Typeface.DEFAULT_BOLD
                setTextColor(Color.WHITE)
                isAllCaps = false
                layoutParams = LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    dp(54)
                ).apply {
                    setMargins(0, 8, 0, 14)
                }
                setOnClickListener {
                    if (DiscoveryEngine.isStreaming) {
                        DiscoveryEngine.stopStreamingFromPhone(this@MainActivity)
                        updateStreamingUi(false, null)
                    } else {
                        DiscoveryEngine.announceNow(this@MainActivity, fullSubnetSweep = true)
                    }
                }
            }
            addView(btnStart)

            val btnDev = Button(this@MainActivity).apply {
                text = "⚙️ Ativar Depuração USB / Wi-Fi"
                textSize = 15f
                typeface = Typeface.DEFAULT_BOLD
                setTextColor(ContextCompat.getColor(this@MainActivity, R.color.ios_blue))
                background = ContextCompat.getDrawable(this@MainActivity, R.drawable.bg_ios_button_secondary)
                isAllCaps = false
                layoutParams = LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    dp(48)
                ).apply {
                    setMargins(0, 0, 0, 4)
                }
                setOnClickListener {
                    try {
                        startActivity(Intent(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS))
                    } catch (_: Exception) {
                        startActivity(Intent(Settings.ACTION_SETTINGS))
                    }
                }
            }
            addView(btnDev)
        }
        connectionView.addView(actionCard)

        val footer = TextView(this).apply {
            text = "Como Conectar:\n1. Conecte PC e celular no mesmo Wi-Fi (ou pareie via Depuração por Wi-Fi) e informe o PIN de Segurança LAN no PC.\n2. Clique em Conectar no card \"$deviceName\" no PC e confirme o pedido na tela do celular; toque em Desativar Transmissão para encerrar a qualquer momento."
            textSize = 13f
            setTextColor(ContextCompat.getColor(this@MainActivity, R.color.ios_text_secondary))
            setPadding(12, 20, 12, 10)
        }
        connectionView.addView(footer)
        container.addView(connectionView)

        // ==================== ABA 2: SOBRE ====================
        aboutView = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
        }

        val devCard = createIosCard().apply {
            addView(createSectionHeader("DESENVOLVEDOR & CRÉDITOS"))

            val devTitle = TextView(this@MainActivity).apply {
                text = "Rafael Franchini (R4LF)"
                textSize = 20f
                typeface = Typeface.DEFAULT_BOLD
                setTextColor(ContextCompat.getColor(this@MainActivity, R.color.ios_text_primary))
                setPadding(0, 4, 0, 6)
            }
            addView(devTitle)

            val devRole = TextView(this@MainActivity).apply {
                text = "Engenharia da Computação • Desenvolvedor de Software Mobile & Full-Stack"
                textSize = 14f
                setTextColor(ContextCompat.getColor(this@MainActivity, R.color.ios_text_secondary))
                setPadding(0, 0, 0, 18)
            }
            addView(devRole)

            addView(createDivider())
            addView(createKeyValueRow("Aplicativo", "PhoneMirror v1.0"))
            addView(createDivider())
            addView(createKeyValueRow("Motor de Vídeo", "scrcpy (30–120 FPS • H.264/H.265/AV1)"))
            addView(createDivider())
            addView(createKeyValueRow("Descoberta de Rede", "UDP Auto-Scan Wi-Fi"))
        }
        aboutView.addView(devCard)

        aboutView.addView(View(this).apply { layoutParams = LinearLayout.LayoutParams(1, 28) })

        val linksCard = createIosCard().apply {
            addView(createSectionHeader("REDES SOCIAIS & PORTFÓLIO"))

            val btnGithub = Button(this@MainActivity).apply {
                text = "🐙 GitHub • @Rafael-Franchini"
                textSize = 16f
                typeface = Typeface.DEFAULT_BOLD
                setTextColor(Color.WHITE)
                background = GradientDrawable().apply {
                    shape = GradientDrawable.RECTANGLE
                    cornerRadius = dp(14).toFloat()
                    setColor(Color.parseColor("#24292E"))
                    setStroke(dp(1), Color.parseColor("#444D56"))
                }
                isAllCaps = false
                layoutParams = LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    dp(52)
                ).apply {
                    setMargins(0, 8, 0, 12)
                }
                setOnClickListener {
                    openUrl(GITHUB_URL)
                }
            }
            addView(btnGithub)

            val btnLinkedin = Button(this@MainActivity).apply {
                text = "💼 LinkedIn • Rafael Franchini"
                textSize = 16f
                typeface = Typeface.DEFAULT_BOLD
                setTextColor(Color.WHITE)
                background = GradientDrawable().apply {
                    shape = GradientDrawable.RECTANGLE
                    cornerRadius = dp(14).toFloat()
                    setColor(Color.parseColor("#0A66C2"))
                }
                isAllCaps = false
                layoutParams = LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    dp(52)
                ).apply {
                    setMargins(0, 0, 0, 12)
                }
                setOnClickListener {
                    openUrl(LINKEDIN_URL)
                }
            }
            addView(btnLinkedin)

            val btnPrivacy = Button(this@MainActivity).apply {
                text = "🔒 Política de Privacidade (LGPD)"
                textSize = 15f
                typeface = Typeface.DEFAULT_BOLD
                setTextColor(ContextCompat.getColor(this@MainActivity, R.color.ios_blue))
                background = ContextCompat.getDrawable(this@MainActivity, R.drawable.bg_ios_button_secondary)
                isAllCaps = false
                layoutParams = LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    dp(48)
                ).apply {
                    setMargins(0, 0, 0, 8)
                }
                setOnClickListener {
                    showPrivacyPolicyDialog()
                }
            }
            addView(btnPrivacy)
        }
        aboutView.addView(linksCard)

        val aboutFooter = TextView(this).apply {
            text = "© 2026 Rafael Franchini. Todos os direitos reservados.\ngithub.com/Rafael-Franchini"
            textSize = 13f
            gravity = Gravity.CENTER
            setTextColor(ContextCompat.getColor(this@MainActivity, R.color.ios_text_secondary))
            setPadding(12, 24, 12, 10)
        }
        aboutView.addView(aboutFooter)
        container.addView(aboutView)

        setContentView(rootScroll)
        switchTab(isAbout = false)
        updateStreamingUi(DiscoveryEngine.isStreaming, DiscoveryEngine.connectedPcName)
        checkIntentForRequest(intent)
    }

    private fun switchTab(isAbout: Boolean) {
        connectionView.visibility = if (isAbout) View.GONE else View.VISIBLE
        aboutView.visibility = if (isAbout) View.VISIBLE else View.GONE

        val activeBg = GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = dp(9).toFloat()
            setColor(ContextCompat.getColor(this@MainActivity, R.color.ios_blue))
        }
        val inactiveBg = GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = dp(9).toFloat()
            setColor(Color.TRANSPARENT)
        }

        tabConnectBtn.background = if (!isAbout) activeBg else inactiveBg
        tabConnectBtn.setTextColor(if (!isAbout) Color.WHITE else Color.parseColor("#98989D"))

        tabAboutBtn.background = if (isAbout) activeBg else inactiveBg
        tabAboutBtn.setTextColor(if (isAbout) Color.WHITE else Color.parseColor("#98989D"))
    }

    private fun openUrl(url: String) {
        try {
            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
        } catch (_: Exception) {}
    }

    private fun showPrivacyPolicyDialog() {
        val dialog = Dialog(this)
        dialog.requestWindowFeature(Window.FEATURE_NO_TITLE)
        dialog.window?.setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))

        val card = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = GradientDrawable().apply {
                shape = GradientDrawable.RECTANGLE
                cornerRadius = dp(22).toFloat()
                setColor(Color.parseColor("#2C2C2E"))
                setStroke(dp(1), Color.parseColor("#3A3A3C"))
            }
            setPadding(dp(22), dp(24), dp(22), dp(20))
        }

        val header = TextView(this).apply {
            text = "🔒 Política de Privacidade & LGPD"
            textSize = 19f
            typeface = Typeface.DEFAULT_BOLD
            setTextColor(Color.WHITE)
            setPadding(0, 0, 0, dp(12))
        }
        card.addView(header)

        val scroll = ScrollView(this).apply {
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                (resources.displayMetrics.heightPixels * 0.55).toInt()
            )
        }

        val policyText = TextView(this).apply {
            text = """
                1. PROCESSAMENTO 100% LOCAL (ZERO NUVEM)
                O PhoneMirror transmite vídeo, áudio opcional (Android 11+) e comandos exclusivamente dentro da sua rede Wi-Fi local (LAN) ou cabo USB direto entre o seu celular e o seu computador. Nenhum dado é enviado para servidores externos.

                2. DADOS UTILIZADOS NA REDE LOCAL E SEGURANÇA
                • Descoberta UDP na LAN (portas 45454 e 45455): nome público do aparelho e IP local privado (ex.: 192.168.x.x) para localizar o dispositivo na mesma rede Wi-Fi.
                • Autenticação por PIN de 6 dígitos + HMAC-SHA256: cada pedido de conexão Wi-Fi é autenticado com PIN temporário, nonce, token de sessão e validação estrita do IP do computador autorizado, exigindo seu aceite explícito na tela do celular.
                • Espelhamento via ADB / scrcpy: vídeo, áudio (Android 11+) e controle UHID nativo funcionam exclusivamente via Depuração USB ou Depuração por Wi-Fi, sem permissões invasivas de captura ou acessibilidade.

                3. GRAVAÇÃO OPCIONAL LOCAL NO PC
                • Quando o usuário ativa a gravação em MP4 no programa do Windows, o arquivo é salvo exclusivamente no disco local do seu computador, sem qualquer envio à nuvem.

                4. DIREITOS DO TITULAR (LGPD - LEI Nº 13.709/2018)
                Como o PhoneMirror não coleta nem armazena dados em nuvem, você mantém controle total e pode gerar um novo PIN ou encerrar a transmissão a qualquer instante pelo botão "Desativar Transmissão".

                5. CONTROLADOR E CONTATO
                • Desenvolvedor: Rafael Franchini (R4LF)
                • GitHub: github.com/Rafael-Franchini
                • LinkedIn: linkedin.com/in/rafael-franchini-37b0a21a4
            """.trimIndent()
            textSize = 14f
            setLineSpacing(0f, 1.25f)
            setTextColor(Color.parseColor("#D1D1D6"))
        }
        scroll.addView(policyText)
        card.addView(scroll)

        val btnClose = Button(this).apply {
            text = "Fechar"
            textSize = 16f
            typeface = Typeface.DEFAULT_BOLD
            setTextColor(Color.WHITE)
            isAllCaps = false
            background = ContextCompat.getDrawable(this@MainActivity, R.drawable.bg_ios_button)
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                dp(48)
            ).apply {
                setMargins(0, dp(16), 0, 0)
            }
            setOnClickListener { dialog.dismiss() }
        }
        card.addView(btnClose)

        dialog.setContentView(card)
        val width = (resources.displayMetrics.widthPixels * 0.90).toInt()
        dialog.window?.setLayout(width, LinearLayout.LayoutParams.WRAP_CONTENT)
        dialog.show()
    }

    override fun onNewIntent(intent: Intent?) {
        super.onNewIntent(intent)
        setIntent(intent)
        checkIntentForRequest(intent)
    }

    override fun onResume() {
        super.onResume()
        DiscoveryEngine.start(this)
        DiscoveryEngine.onConnectionRequest = { pcName, pcAddr, pcPort, nonce, sessionToken ->
            showConnectionRequestDialog(pcName, pcAddr, pcPort, nonce, sessionToken)
        }
        DiscoveryEngine.onStreamingStateChanged = { streaming, pcName ->
            updateStreamingUi(streaming, pcName)
        }
        pinValueText.text = DiscoveryEngine.getPin()
        updateStreamingUi(DiscoveryEngine.isStreaming, DiscoveryEngine.connectedPcName)
        pendingDialogKey?.let { (addr, token) ->
            if (!DiscoveryEngine.hasPendingRequest(addr, token)) {
                requestDialog?.dismiss()
                requestDialog = null
                pendingDialogKey = null
            }
        }
        if (requestDialog?.isShowing != true) {
            DiscoveryEngine.consumeOrPeekPendingRequest()?.let { pending ->
                showConnectionRequestDialog(
                    pending.pcName,
                    pending.pcAddress,
                    pending.pcPort,
                    pending.nonce,
                    pending.sessionToken
                )
            }
        }
        DiscoveryEngine.announceNow(this, fullSubnetSweep = true)
    }

    override fun onPause() {
        super.onPause()
        DiscoveryEngine.onConnectionRequest = null
        DiscoveryEngine.onStreamingStateChanged = null
    }

    override fun onDestroy() {
        pendingDialogKey?.let { (addr, token) ->
            DiscoveryEngine.cancelPendingRequest(addr, token)
        }
        pendingDialogKey = null
        requestDialog?.dismiss()
        requestDialog = null
        super.onDestroy()
    }

    private fun checkIntentForRequest(intent: Intent?) {
        val pcName = intent?.getStringExtra("request_pc_name")?.takeIf { it.isNotBlank() } ?: return
        val pcIp = intent.getStringExtra("request_pc_ip")?.takeIf { it.isNotBlank() } ?: return
        val pcPort = intent.getIntExtra("request_pc_port", -1)
        val nonce = intent.getStringExtra("request_nonce")?.takeIf { it.isNotBlank() } ?: return
        val sessionToken = intent.getStringExtra("request_session_token")?.takeIf { it.isNotBlank() } ?: return

        intent.removeExtra("request_pc_name")
        intent.removeExtra("request_pc_ip")
        intent.removeExtra("request_pc_port")
        intent.removeExtra("request_nonce")
        intent.removeExtra("request_session_token")

        if (pcPort <= 0) {
            DiscoveryEngine.cancelPendingRequestByIp(pcIp, sessionToken)
            return
        }

        if (isFinishing || isDestroyed) {
            DiscoveryEngine.cancelPendingRequestByIp(pcIp, sessionToken)
            return
        }

        Thread {
            try {
                val addr = InetAddress.getByName(pcIp)
                runOnUiThread {
                    if (isFinishing || isDestroyed) {
                        DiscoveryEngine.cancelPendingRequest(addr, sessionToken)
                    } else if (DiscoveryEngine.hasPendingRequest(addr, sessionToken)) {
                        showConnectionRequestDialog(pcName, addr, pcPort, nonce, sessionToken)
                    }
                }
            } catch (_: Exception) {
                DiscoveryEngine.cancelPendingRequestByIp(pcIp, sessionToken)
            }
        }.start()
    }

    private fun showConnectionRequestDialog(
        pcName: String,
        pcAddress: InetAddress,
        pcPort: Int,
        nonce: String,
        sessionToken: String
    ) {
        if (isFinishing || isDestroyed) {
            DiscoveryEngine.cancelPendingRequest(pcAddress, sessionToken)
            return
        }
        if (requestDialog?.isShowing == true && pendingDialogKey == (pcAddress to sessionToken)) {
            return
        }
        requestDialog?.dismiss()
        pendingDialogKey = pcAddress to sessionToken
        switchTab(isAbout = false)

        val dialog = Dialog(this)
        dialog.requestWindowFeature(Window.FEATURE_NO_TITLE)
        dialog.setCancelable(false)
        dialog.window?.setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))

        val card = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            background = GradientDrawable().apply {
                shape = GradientDrawable.RECTANGLE
                cornerRadius = dp(22).toFloat()
                setColor(Color.parseColor("#2C2C2E"))
                setStroke(dp(1), Color.parseColor("#3A3A3C"))
            }
            setPadding(dp(24), dp(26), dp(24), dp(22))
        }

        val iconView = TextView(this).apply {
            text = "💻"
            textSize = 38f
            gravity = Gravity.CENTER
            setPadding(0, 0, 0, dp(10))
        }
        card.addView(iconView)

        val titleView = TextView(this).apply {
            text = "Aceitar Transmissão?"
            textSize = 21f
            typeface = Typeface.DEFAULT_BOLD
            gravity = Gravity.CENTER
            setTextColor(Color.WHITE)
            setPadding(0, 0, 0, dp(8))
        }
        card.addView(titleView)

        val hostIp = pcAddress.hostAddress ?: "IP desconhecido"
        val msgView = TextView(this).apply {
            text = "O computador \"$pcName\" ($hostIp) validou o PIN de segurança (HMAC-SHA256) e quer iniciar o espelhamento via Wi-Fi."
            textSize = 15f
            gravity = Gravity.CENTER
            setTextColor(Color.parseColor("#AEAEB2"))
            setPadding(dp(4), 0, dp(4), dp(22))
        }
        card.addView(msgView)

        val btnAccept = Button(this).apply {
            text = "✓ Aceitar e Transmitir Tela"
            textSize = 16f
            typeface = Typeface.DEFAULT_BOLD
            setTextColor(Color.WHITE)
            isAllCaps = false
            background = GradientDrawable().apply {
                shape = GradientDrawable.RECTANGLE
                cornerRadius = dp(14).toFloat()
                setColor(Color.parseColor("#30D158"))
            }
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                dp(52)
            ).apply {
                setMargins(0, 0, 0, dp(10))
            }
            setOnClickListener {
                pendingDialogKey = null
                dialog.dismiss()
                requestDialog = null
                DiscoveryEngine.respondToPcRequest(
                    this@MainActivity,
                    true,
                    pcName,
                    pcAddress,
                    pcPort,
                    nonce,
                    sessionToken
                )
            }
        }
        card.addView(btnAccept)

        val btnReject = Button(this).apply {
            text = "✕ Recusar Conexão"
            textSize = 15f
            typeface = Typeface.DEFAULT_BOLD
            setTextColor(Color.parseColor("#FF453A"))
            isAllCaps = false
            background = GradientDrawable().apply {
                shape = GradientDrawable.RECTANGLE
                cornerRadius = dp(14).toFloat()
                setColor(Color.parseColor("#3A2325"))
            }
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                dp(48)
            )
            setOnClickListener {
                pendingDialogKey = null
                dialog.dismiss()
                requestDialog = null
                DiscoveryEngine.respondToPcRequest(
                    this@MainActivity,
                    false,
                    pcName,
                    pcAddress,
                    pcPort,
                    nonce,
                    sessionToken
                )
            }
        }
        card.addView(btnReject)

        dialog.setContentView(card)
        val width = (resources.displayMetrics.widthPixels * 0.88).toInt()
        dialog.window?.setLayout(width, LinearLayout.LayoutParams.WRAP_CONTENT)
        requestDialog = dialog
        dialog.show()
    }

    private fun updateStreamingUi(streaming: Boolean, pcName: String?) {
        val hasWifi = DiscoveryEngine.getWifiIpAddress() != null
        if (streaming) {
            val target = if (!pcName.isNullOrBlank()) pcName else "o PC"
            statusBadge.text = "● Transmitindo para $target"
            statusBadge.setTextColor(ContextCompat.getColor(this, R.color.ios_green))
            btnStart.text = "⏹ Desativar Transmissão"
            btnStart.setTextColor(Color.WHITE)
            btnStart.background = GradientDrawable().apply {
                shape = GradientDrawable.RECTANGLE
                cornerRadius = dp(14).toFloat()
                setColor(Color.parseColor("#FF453A"))
            }
            btnStart.isEnabled = true
        } else {
            statusBadge.text = if (hasWifi) "● Visível para o PC no Wi-Fi" else "● Conecte-se ao Wi-Fi"
            statusBadge.setTextColor(
                ContextCompat.getColor(
                    this,
                    if (hasWifi) R.color.ios_green else R.color.ios_blue
                )
            )
            btnStart.text = if (hasWifi) "📡 Anunciar Aparelho no Wi-Fi" else "● Conecte-se ao Wi-Fi"
            btnStart.setTextColor(Color.WHITE)
            btnStart.background = if (hasWifi) {
                ContextCompat.getDrawable(this, R.drawable.bg_ios_button)
            } else {
                GradientDrawable().apply {
                    shape = GradientDrawable.RECTANGLE
                    cornerRadius = dp(14).toFloat()
                    setColor(Color.parseColor("#3A3A3C"))
                }
            }
            btnStart.isEnabled = hasWifi
        }
    }

    private fun createIosCard(): LinearLayout {
        return LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = ContextCompat.getDrawable(this@MainActivity, R.drawable.bg_ios_card)
            setPadding(40, 28, 40, 28)
        }
    }

    private fun createSectionHeader(title: String): TextView {
        return TextView(this).apply {
            text = title
            textSize = 13f
            typeface = Typeface.DEFAULT_BOLD
            setTextColor(ContextCompat.getColor(this@MainActivity, R.color.ios_text_secondary))
            setPadding(0, 0, 0, 14)
        }
    }

    private fun createKeyValueRow(label: String, value: String): LinearLayout {
        return LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 16, 0, 16)

            val tvLabel = TextView(this@MainActivity).apply {
                text = label
                textSize = 15f
                setTextColor(ContextCompat.getColor(this@MainActivity, R.color.ios_text_primary))
                layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
            }
            addView(tvLabel)

            val tvValue = TextView(this@MainActivity).apply {
                text = value
                textSize = 15f
                typeface = Typeface.DEFAULT_BOLD
                setTextColor(ContextCompat.getColor(this@MainActivity, R.color.ios_text_secondary))
            }
            addView(tvValue)
        }
    }

    private fun createDivider(): View {
        return View(this).apply {
            setBackgroundColor(ContextCompat.getColor(this@MainActivity, R.color.ios_separator))
            layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 1)
        }
    }

    private fun dp(value: Int): Int {
        return (value * resources.displayMetrics.density).toInt()
    }
}
