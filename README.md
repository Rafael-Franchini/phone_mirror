<div align="center">

# 📱⚡ PhoneMirror

**Espelhamento e controle de celulares Android no Windows a até 120 FPS — feito para jogar e usar o celular no PC sem complicação e 100% sem assinatura.**

[![Plataforma Windows](https://img.shields.io/badge/Windows-10%20%2F%2011%20(x64)-0a84ff?style=for-the-badge&logo=windows&logoColor=white)](https://github.com/Rafael-Franchini/phone_mirror/releases/latest)
[![Android Companion](https://img.shields.io/badge/Android-Companion%20APK-30d158?style=for-the-badge&logo=android&logoColor=white)](https://github.com/Rafael-Franchini/phone_mirror/releases/latest)
[![Linguagem Rust](https://img.shields.io/badge/Rust-Nativo%20%2B%20egui-ff9f0a?style=for-the-badge&logo=rust&logoColor=white)](./Cargo.toml)
[![Licença Apache 2.0](https://img.shields.io/badge/Licen%C3%A7a-Apache%202.0-64d2ff?style=for-the-badge)](./Cargo.toml)
[![100% Grátis](https://img.shields.io/badge/Assinatura-R%24%200%2C00%20(Zero%20Paywall)-30d158?style=for-the-badge)](#por-que-o-phonemirror)

<p align="center">
  <a href="https://github.com/Rafael-Franchini/phone_mirror/releases/latest"><strong>⬇️ Baixar Instalador Windows</strong></a> •
  <a href="https://github.com/Rafael-Franchini/phone_mirror/releases/latest"><strong>📲 Baixar App Android</strong></a> •
  <a href="./index.html"><strong>🌐 Site de Apresentação</strong></a> •
  <a href="./politica-privacidade.html"><strong>🛡️ Privacidade (LGPD)</strong></a>
</p>

</div>

---

## 🎯 Por que o PhoneMirror?

A maioria dos programas de espelhamento cobra mensalidade para liberar 60/120 FPS, adiciona marca d'água, exige conta na nuvem ou obriga você a digitar endereços IP toda vez. O **PhoneMirror** resolve isso com um motor nativo em **Rust** + pipeline de vídeo **scrcpy**:

- **Zero dependência externa:** o instalador já inclui `scrcpy.exe`, `adb.exe`, `scrcpy-server` e todas as DLLs necessárias em `{app}\scrcpy`. Não é preciso instalar nada à parte.
- **Zero Assinatura, Zero Conta, Zero Anúncios:** tudo liberado localmente na sua máquina.
- **120 FPS & 16 Mbps (Perfil Competitivo):** baixíssima latência via **Cabo USB** ou **Wi-Fi 5 GHz**, ideal para jogos e uso diário.
- **Pareamento Wi-Fi sem cabo (Android 11+):** use **Parear Android 11+** no PC, informe o código de 6 dígitos exibido pelo Android e conecte sem USB.
- **Descoberta automática com PIN:** o app Companion anuncia o aparelho na LAN e exige um **PIN de 6 dígitos** confirmado no celular, com assinatura **HMAC-SHA256**.
- **Áudio, gravação e codecs:** ouça o áudio do celular (Android 11+), grave a tela em MP4 local, escolha **H.264**, **H.265** ou **AV1** e alterne entre perfis de 120/60/30 FPS.
- **Teclado e Gamepad UHID Nativo:** periféricos reconhecidos pelo Android como hardware físico (`--keyboard=uhid`, `--gamepad=uhid`).
- **Reconexão automática:** se o `scrcpy` cair inesperadamente, o app tenta reconectar até 5 vezes com backoff, sem interromper sua sessão.
- **Modo Tela Apagada e bandeja do sistema:** use o celular pelo monitor do PC com a tela física desligada e mantenha o app leve em segundo plano.

---

## 📦 Download e Instalação

Os binários oficiais ficam na página de **Releases** do GitHub — o repositório não versiona `.exe` nem `.apk`:

| Arquivo | Plataforma | Descrição |
| :--- | :--- | :--- |
| **[PhoneMirror_Setup.exe](https://github.com/Rafael-Franchini/phone_mirror/releases/latest)** | Windows 10 / 11 (x64) | Instalador completo com a GUI nativa, `scrcpy`, `adb`, `scrcpy-server`, DLLs, atalhos e desinstalador. |
| **[PhoneMirror.apk](https://github.com/Rafael-Franchini/phone_mirror/releases/latest)** | Android 8.0+ (API 26–35) | App Companion opcional para descoberta automática na LAN, exibição do PIN e autorização/parada da transmissão. |

> [!TIP]
> **Nada de dependências manuais:** o instalador já leva o motor de vídeo completo. Se você preferir uma instalação portátil, coloque `scrcpy.exe` e `adb.exe` em uma pasta `scrcpy` ao lado de `phone_mirror_gui.exe`, ou defina `SCRCPY_PATH` e `ADB_PATH`.

---

## 🚀 Como Usar

### Opção A — Wi-Fi Android 11+ (sem cabo)

1. **No Celular:** ative **Depuração por Wi-Fi** em *Opções do Desenvolvedor* e abra **Depuração sem fio → Parear dispositivo com código**.
2. **No PC:** abra o PhoneMirror, escolha **Wi-Fi** e use **Parear Android 11+**, informando `IP:porta` e o código de 6 dígitos exibido no celular.
3. **Conecte:** informe o `IP:porta` de conexão e clique em **Conectar**. O Android pedirá a autorização RSA uma única vez.

### Opção A2 — Wi-Fi com o app Companion

1. **No Celular:** instale o APK, conecte PC e celular na mesma rede e abra o app. Ele exibe um **PIN de Segurança LAN** de 6 dígitos.
2. **No PC:** clique em **Varredura**, selecione o aparelho encontrado, digite o PIN exibido no celular e conecte.
3. **Confirme:** toque em **Permitir** no popup do celular. A sessão pode ser encerrada pelo PC ou pelo botão **Desativar Transmissão** no Android.

### Opção B — Cabo USB (latência mínima)

1. **No Celular:** ative **Depuração USB** e conecte o cabo ao PC.
2. **No PC:** mude para a aba **Cabo USB** e clique em **Conectar**.
3. **Pronto:** autorize a chave RSA na tela do celular (apenas na 1ª vez).

> [!IMPORTANT]
> No modo Wi-Fi, o computador e o celular devem estar na **mesma rede local**. Para 120 FPS estáveis sem fio, recomenda-se rede **Wi-Fi 5 GHz**. O PIN e o token de sessão protegem a descoberta/controle UDP contra spoofing na LAN.

---

## ⚡ Controles e Recursos Técnicos

| Controle | Opções | Como é aplicado |
| :--- | :--- | :--- |
| **Perfis** | Competitivo (120 FPS / 16 Mbps / 1920 px), Produtividade (60 FPS / 8 Mbps / 1920 px), Economia (30 FPS / 4 Mbps / 1280 px) | `--max-fps`, `--video-bit-rate`, `--max-size` |
| **Codec** | H.264, H.265 (HEVC), AV1 | `--video-codec=h264\|h265\|av1` |
| **Áudio** | Ativado/desativado (requer Android 11+) | `--no-audio` quando desativado |
| **Gravação** | MP4 local em `Vídeos\PhoneMirror` ou caminho escolhido | `--record=<arquivo>.mp4` |
| **Tela apagada** | Liga/desliga | `--turn-screen-off` |
| **Controles** | Teclado e gamepad UHID | `--keyboard=uhid --gamepad=uhid` |
| **Reconexão** | Até 5 tentativas com backoff de 1–16 s | Automática em quedas inesperadas |

### Segurança da LAN (Companion)

- PIN numérico de **6 dígitos** gerado com `SecureRandom`, regenerável a qualquer momento no app Android.
- Cada requisição envia `nonce` e `session_token` aleatórios assinados com **HMAC-SHA256**.
- O PC valida o IP de origem e a assinatura; o Android só aceita o PC autorizado e mantém a sessão vinculada ao token.
- Pacotes `PHONEMIRROR_STOP` são **unicast** para o IP autorizado, nunca em broadcast.
- O APK declara apenas permissões de rede/multicast: `INTERNET`, `ACCESS_NETWORK_STATE`, `ACCESS_WIFI_STATE` e `CHANGE_WIFI_MULTICAST_STATE`. Não há captura de tela, acessibilidade nem serviço em primeiro plano.

```mermaid
flowchart LR
    subgraph Android["📱 Celular Android"]
        APK["PhoneMirror.apk\n(UDP + PIN/HMAC)"]
        SCR["scrcpy-server\n(Vídeo + Áudio + UHID)"]
    end

    subgraph Rede["⚡ Conexão Local (LAN / USB)"]
        UDP["Descoberta & Controle\n100% Local (Sem Nuvem)"]
        STREAM["H.264 / H.265 / AV1\n30–120 FPS"]
    end

    subgraph Windows["💻 PC Windows (Rust)"]
        GUI["phone_mirror_gui.exe\n(eframe / egui + Tray)"]
        PLAYER["Janela de Jogo\n(Teclado + Gamepad UHID)"]
    end

    APK <-->|"Auto-Discovery + PIN"| UDP <--> GUI
    SCR <-->|"ADB TCP/IP ou USB"| STREAM <--> PLAYER
    GUI -->|"Gerencia Processo"| PLAYER
```

### Arquitetura do Workspace

O projeto mantém apenas as crates usadas pelo binário final:

- **[`crates/adb`](./crates/adb)** — cliente ADB assíncrono, resolução não-fatal de `adb.exe`, pareamento (`adb pair`), descoberta UDP, HMAC-SHA256 e validação de sessão.
- **[`crates/player`](./crates/player)** — GUI nativa (`eframe`/`egui`), bandeja do sistema, resolução de `scrcpy`, perfis/codecs/áudio/gravação, reconexão automática e locks resilientes.
- **[`android-companion`](./android-companion)** — app Android mínimo para descoberta na LAN, PIN e autorização.
- **[`scripts/fetch-scrcpy.ps1`](./scripts/fetch-scrcpy.ps1)** — baixa e valida o pacote oficial do `scrcpy` em tempo de build.
- **[`installer.iss`](./installer.iss)** — instalador Inno Setup que empacota a GUI + `{app}\scrcpy\*`.

As antigas crates de protótipo (`protocol`, `media`, `input`, `transport`, `session`) foram removidas por não participarem do runtime.

---

## 🌐 Site de Apresentação

- **Arquivo:** [`index.html`](./index.html)
- **Privacidade:** [`politica-privacidade.html`](./politica-privacidade.html)
- **Visualização local:** abra `index.html` em qualquer navegador moderno ou publique via **GitHub Pages**.

---

## 🛠️ Compilação e Empacotamento (Desenvolvedores)

```powershell
# 1. Testes e lint do workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings

# 2. Binário GUI otimizado
cargo build --release -p phone_mirror_player --bin phone_mirror_gui

# 3. Baixar scrcpy/adb oficiais para staging (valida SHA256)
pwsh -File scripts/fetch-scrcpy.ps1

# 4. Compilar o instalador (Inno Setup 6)
& "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" installer.iss
```

APK Android:

```powershell
cd android-companion
.\gradlew.bat testDebugUnitTest assembleDebug --no-daemon --console=plain
```

O workflow de **CI** roda testes Rust, Clippy, testes/build Gradle, validação Playwright e a compilação do instalador com os binários obtidos em tempo de build. O workflow de **Release** publica `PhoneMirror_Setup.exe` e `PhoneMirror.apk` como assets — nada de binários rastreados no Git.

---

## 🛡️ Privacidade e Segurança (LGPD)

- **Processamento 100% local:** nenhum frame de vídeo, áudio ou toque passa por servidores externos.
- **Sem permissões invasivas no Android:** o Companion não usa captura de tela, acessibilidade nem serviço em primeiro plano; quem executa o espelhamento é o `scrcpy` via ADB autorizado.
- **Consentimento explícito:** o celular pede autorização antes da primeira conexão e pode encerrar a transmissão a qualquer momento.
- **Gravação opcional:** quando você ativa **Gravar tela**, o MP4 é salvo apenas no disco local do PC.
- Consulte os termos completos em [`politica-privacidade.html`](./politica-privacidade.html).

---

<div align="center">

Desenvolvido por **Rafael Franchini (R4LF)**  
[🐙 GitHub (@Rafael-Franchini)](https://github.com/Rafael-Franchini) • [💼 LinkedIn](https://www.linkedin.com/in/rafael-franchini-37b0a21a4/)

</div>
