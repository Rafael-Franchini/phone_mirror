# Plano de Implementação e Remediação — PhoneMirror

Este documento define o plano técnico de implementação, correção de segurança, empacotamento zero-dependency e validação para tornar o **PhoneMirror** pronto para uso por usuários finais no Windows 10/11 (x64) e Android 8.0+ (API 26–35).

---

## 1. Visão Geral e Requisitos (R1–R5)

| Requisito | Escopo | Problema Atual (Evidência) | Objetivo Final |
| :--- | :--- | :--- | :--- |
| **R1** | `crates/adb`, `crates/player`, `installer.iss`, `scripts/` | Panic no startup quando `adb` não existe (`crates/player/src/main.rs:214`), exigência manual de `winget install Genymobile.scrcpy` (`main.rs:403`), `AdbClient::new()` retorna `Ok("adb")` sem verificar existência (`crates/adb/src/lib.rs:69`), `installer.iss` não empacota `scrcpy`/`adb` (`installer.iss:31-37`). | Inicialização não-fatal sem `unwrap()`, resolução priorizando `current_exe().parent()` e `<exe_dir>\scrcpy\`, erro recuperável na UI, script `scripts/fetch-scrcpy.ps1` e instalador zero-dependency empacotando `{app}\scrcpy\`. |
| **R2** | `crates/adb`, `crates/player`, `android-companion/` | Sem suporte a `adb pair ip:porta codigo` nem reconexão automática; protocolo UDP LAN (`45454`/`45455`) sem autenticação (`crates/adb/src/lib.rs:246-430`), `enableManualStreaming` aceita qualquer PC (`ScreenCaptureService.kt:92-100, 211`), `recv_from` ignora IP de origem (`crates/adb/src/lib.rs:387, 422`), `PHONEMIRROR_STOP` enviado via broadcast `255.255.255.255` (`ScreenCaptureService.kt:170`). | Pareamento Wi-Fi Android 11+ (`adb pair`) + conexão direta `ip:port`, reconexão automática limitada, e protocolo UDP LAN autenticado com **PIN de 6 dígitos (`SecureRandom`) + HMAC-SHA256 + nonce + `session_token` + IP pinning** e `STOP` estritamente unicast. |
| **R3** | `android-companion/` | `AndroidManifest.xml:8-9, 28-44` declara `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PROJECTION`, `ScreenCaptureService` e `InputAccessibilityService` sem uso real (espelhamento é via `scrcpy`/ADB); `MainActivity.kt:200-217, 421-425` exibe botão de acessibilidade e texto LGPD obsoleto. | Remoção completa de permissões e serviços legados de `MediaProjection` e `AccessibilityService`, extração de `DiscoveryEngine` para `DiscoveryEngine.kt`, atualização da UI e política LGPD no app Android. |
| **R4** | `crates/player` | UI expõe apenas `Quality::{Fps60, Fps120}` (`main.rs:34-37`), trava `--max-size=1920` e `--video-codec=h264` (`main.rs:378`), sem áudio explícito, gravação MP4, codec H.265/AV1 ou perfil 30 FPS; `.lock().unwrap()` em mutexes (`main.rs:390, 394, 483`); `App::connect()` morto (`main.rs:332`). | Controles para **Áudio** (Android 11+ / `--no-audio`), **Gravação MP4** (`--record`), **Codec** (`H.264`/`H.265`/`AV1`), **Perfis** (`Competitivo 120 FPS`, `Produtividade 60 FPS`, `Economia 30 FPS`), tratamento resiliente de mutex (`unwrap_or_else(|e| e.into_inner())`) e limpeza de código morto/clippy. |
| **R5** | `Cargo.toml`, `.gitignore`, `.github/`, `README.md`, `index.html`, `politica-privacidade.html` | 5 crates protótipo não utilizadas (`protocol`, `media`, `input`, `transport`, `session` em `Cargo.toml:5-9`), binários rastreados no Git (`PhoneMirror.apk`, `PhoneMirror_Setup.exe`, `assets/scrcpy-server-v3.1`), ausência de CI/Release workflows, docs/web mencionando permissões antigas e `winget`. | Remoção das crates e binários rastreados, `.gitignore` atualizado (`*.exe`, `*.apk`, `staging/`), workflows GitHub Actions (`ci.yml`, `release.yml`), sincronização de docs/web e validação com `playwright-cli`. |

---

## 2. Arquitetura Alvo e Decisões Técnicas

### 2.1 Componentes Principais
1. **Desktop GUI (`crates/player` -> `phone_mirror_gui.exe`)**:
   - Aplicação `eframe`/`egui` com suporte à bandeja do sistema Win32 (`tray-icon` + `windows-sys`).
   - Armazena `Option<AdbClient>` para nunca entrar em pânico quando `adb.exe` estiver ausente.
   - Gerencia descoberta USB/Wi-Fi, pareamento Android 11+ (`adb pair`), autenticação opcional com PIN do Companion (para modo Companion Wi-Fi) ou conexão direta ADB (`ip:porta`), construção de argumentos `scrcpy.exe` (`ScrcpyLaunchConfig`) e reconexão automática limitada.
2. **Núcleo ADB e Autenticação LAN (`crates/adb` -> `phone_mirror_adb`)**:
   - Wrapper assíncrono (`tokio::process::Command`) para `adb` (`devices`, `pair`, `connect`, `disconnect`, `tcpip`, `push`, `shell`).
   - Implementação em Rust puro de `HMAC-SHA256`, comparação em tempo constante (`constant_time_eq`) e máquina de protocolo UDP autenticado (`45454`/`45455`).
3. **Android Companion (`android-companion/`, API 26–35)**:
   - Aplicativo Kotlin leve contendo apenas permissões de rede/multicast (`INTERNET`, `ACCESS_NETWORK_STATE`, `ACCESS_WIFI_STATE`, `CHANGE_WIFI_MULTICAST_STATE`).
   - Separação arquitetural entre lógica pura de JVM (`LanProtocol.kt`: `LanCrypto` + `LanSessionEngine`) e camada Android (`DiscoveryEngine.kt` + `MainActivity.kt`), permitindo testes unitários JUnit 4 rápidos sem Robolectric.
4. **Empacotamento e Automação (`scripts/fetch-scrcpy.ps1`, `installer.iss`, `.github/workflows/`)**:
   - Obtenção dos binários oficiais do `scrcpy` (que incluem `scrcpy.exe`, `scrcpy-server`, `adb.exe` e DLLs) em tempo de build, sem versionar `.exe`/`.apk` no repositório Git.

### 2.2 Decisões de Limpeza Arquitetural
- **Remoção das 5 crates não utilizadas (`protocol`, `media`, `input`, `transport`, `session`) e `assets/scrcpy-server-v3.1`**: O espelhamento em produção ocorre via processo gerenciado `scrcpy.exe` + `adb.exe`; manter crates de protótipo vazias/desconectadas no workspace gera dependência morta (`crates/player/Cargo.toml:13-15`) e amplia superfície de manutenção sem uso em runtime.
- **Remoção de `ScreenCaptureService` e `InputAccessibilityService`**: O `scrcpy` realiza captura de vídeo e injeção UHID nativa diretamente via servidor ADB sem exigir `MediaProjection` nem `BIND_ACCESSIBILITY_SERVICE` no aplicativo Companion.

---

## 3. Contratos de Interface

### 3.1 Contrato 1 — Protocolo UDP LAN Autenticado (`crates/adb` ↔ `android-companion/LanProtocol.kt` + `DiscoveryEngine.kt`)

- **Portas**:
  - Companion escuta em UDP `45454` (`DISCOVERY_PORT`).
  - PC escuta em UDP `45455` (`PC_NOTIFY_PORT`) para notificações assíncronas (`PHONEMIRROR_HERE`, `PHONEMIRROR_STOP`) e em porta efêmera para respostas síncronas (`REQUEST_STREAM`, `PING`).
- **Primitivas Criptográficas e Sanitização**:
  - `HMAC-SHA256(key = pin_utf8_bytes, message = payload_utf8_bytes)` codificado em hexadecimal minúsculo (64 caracteres).
  - Comparação em tempo constante (`MessageDigest.isEqual` após validação estrita de 64 chars hex minúsculos no Kotlin; `constant_time_eq` em Rust).
  - `pin`: string numérica de 6 dígitos (`000000`–`999999`), gerada via `SecureRandom` no startup do Android (com botão para regenerar na UI, invalidando qualquer sessão ativa/autorizada) e informada pelo usuário na UI do PC.
  - `nonce`: 16 bytes aleatórios (32 caracteres hexadecimais minúsculos) por mensagem.
  - `session_token`: 16 bytes aleatórios (32 caracteres hexadecimais minúsculos) gerado pelo PC a cada requisição de stream.
  - **Sanitização**: `pc_name` e `device_name` devem remover `|`, `\r` e `\n` antes da serialização/exibição; pacotes contendo `\r` ou `\n` em campos de entrada devem ser rejeitados.
- **Fluxos e Formatos de Pacote**:
  1. **Descoberta**:
     - PC → Celular (`45454`): `PHONEMIRROR_DISCOVER`
     - Celular → PC (`pkt.port` e `45455`): `PHONEMIRROR_HERE|<name>|<ip>|<adb_port>` (padrão `adb_port=5555`).
  2. **Autorização de Transmissão**:
     - PC → `<target_ip>:45454`: `PHONEMIRROR_REQUEST_STREAM|<pc_name>|<nonce>|<session_token>|<sig>`
       onde `sig = HMAC_SHA256(pin, "REQ|<pc_name>|<nonce>|<session_token>")`.
     - Android valida `nonce`/`session_token` (32 hex minúsculos) e `sig` contra `currentPin`:
       - Se inválido: responde para `(pkt.address, pkt.port)` com `PHONEMIRROR_AUTH_FAILED|<nonce_sanitizado>` (não abre diálogo, não altera estado).
       - Se válido:
         - Auto-aceita **somente** se `isStreaming && pkt.address == authorizedPcIp && session_token == authorizedSessionToken`.
         - Caso contrário, abre prompt ao usuário (`MainActivity`). Ao aceitar: registra `authorizedPcIp = pkt.address`, `authorizedSessionToken = session_token`, `isStreaming = true` e responde `PHONEMIRROR_ACCEPT|<nonce>|<resp_sig>` onde `resp_sig = HMAC_SHA256(pin, "ACCEPT|<nonce>|<session_token>")`.
         - Ao recusar: responde `PHONEMIRROR_REJECT|<nonce>|<resp_sig>` onde `resp_sig = HMAC_SHA256(pin, "REJECT|<nonce>|<session_token>")`.
     - PC valida: `src_addr.ip() == target_ip` **e** `packet_nonce == nonce` **e** `resp_sig` correspondente a `ACCEPT` ou `REJECT`.
  3. **Keepalive Ping**:
     - PC → `<target_ip>:45454`: `PHONEMIRROR_PING|<session_token>|<nonce>|<sig>` onde `sig = HMAC_SHA256(pin, "PING|<session_token>|<nonce>")`.
     - Android valida `pkt.address == authorizedPcIp`, `session_token == authorizedSessionToken` e `sig`. Responde `PHONEMIRROR_OK|<nonce>|<resp_sig>` (`HMAC(pin, "OK|<session_token>|<nonce>")`) se `isStreaming`, ou `PHONEMIRROR_STOP|<nonce>|<resp_sig>` (`HMAC(pin, "STOP|<session_token>|<nonce>")`) caso o usuário tenha parado no celular.
     - PC valida `src_addr.ip() == target_ip`, `nonce` e `resp_sig`.
  4. **Parada pelo PC (`PC_STOP`)**:
     - PC → `<target_ip>:45454`: `PHONEMIRROR_PC_STOP|<session_token>|<nonce>|<sig>` onde `sig = HMAC_SHA256(pin, "PC_STOP|<session_token>|<nonce>")`.
     - Android valida `pkt.address == authorizedPcIp`, `session_token == authorizedSessionToken` e `sig` antes de limpar o estado da sessão.
  5. **Parada pelo Celular (`STOP`)**:
     - Celular → **`authorizedPcIp:45455` apenas** (proibido broadcast `255.255.255.255`):
       `PHONEMIRROR_STOP|<name>|<ip>|<nonce>|<sig>` onde `sig = HMAC_SHA256(pin, "STOP|<authorizedSessionToken>|<nonce>")`.
     - Ao parar pelo celular, o Android define `isStreaming = false` mantendo temporariamente `authorizedPcIp` e `authorizedSessionToken` até novo pareamento, `regeneratePin()` ou `PC_STOP`, garantindo resposta `PHONEMIRROR_STOP` assinada a um `PING` imediato do PC.
     - O listener do PC na porta `45455` valida `src_addr.ip() == active_target_ip` e `sig` com `(pin, session_token)` ativos antes de emitir `PhoneStoppedStream`.

### 3.2 Contrato 2 — API Pública `crates/adb` (`crates/player` ↔ `crates/adb`)

- `AdbClient::new() -> Result<Self, AdbError>` (além de `resolve_adb_path_with(exe_dir, env_adb, winget_root, sdk_dirs, path_dirs) -> Result<PathBuf, AdbError>` para testes determinísticos).
- `AdbClient::pair(&self, ip_port: &str, code: &str) -> Result<String, AdbError>`
- `request_stream_authorization_with_pin(target_ip: &str, pin: &str) -> Result<StreamAuthSession, AdbError>` (ou método equivalente em `AdbClient`) retornando `StreamAuthSession { target_ip, pin, session_token }`.
- `notify_pc_stopped_auth(session: &StreamAuthSession)`
- `check_phone_stopped_auth(session: &StreamAuthSession) -> bool`
- `verify_phone_stop_packet(packet: &str, src_ip: IpAddr, session: &StreamAuthSession) -> bool`
- Funções públicas auxiliares: `hmac_sha256_hex(key: &[u8], msg: &[u8]) -> String` e `constant_time_eq(a: &[u8], b: &[u8]) -> bool`.

### 3.3 Contrato 3 — Layout Empacotado (`installer.iss` ↔ `crates/adb` / `crates/player`)

- O instalador instala:
  - `{app}\phone_mirror_gui.exe`
  - `{app}\scrcpy\scrcpy.exe`
  - `{app}\scrcpy\adb.exe`
  - `{app}\scrcpy\scrcpy-server`
  - `{app}\scrcpy\*.dll` (dependências nativas distribuídas com o `scrcpy` oficial)
- Ordem de resolução de `resolve_adb_path` e `resolve_scrcpy_path`:
  1. Variável de ambiente (`ADB_PATH` / `SCRCPY_PATH`), validando existência em disco.
  2. `<exe_dir>\<bin>` e `<exe_dir>\scrcpy\<bin>`.
  3. Diretório WinGet (`%LOCALAPPDATA%\Microsoft\WinGet\Packages\Genymobile.scrcpy*`) e Android SDK (apenas `adb.exe`).
  4. Busca no `PATH` (verificando existência real do arquivo em disco).

---

## 4. Plano Detalhado por Requisito (R1–R5)

### R1 — Empacotamento Zero-Dependency e Inicialização Segura
- **`crates/adb/src/lib.rs:37-70`**: Substituir `AdbClient::new()` atual (que usa caminho fixo `scrcpy-win64-v5.0.1` na linha 49 e retorna `Ok("adb")` na linha 69) por `resolve_adb_path_with(...)` seguindo a ordem do Contrato 3 e retornando `Err(AdbError::NotFound)` se nenhum binário válido existir.
- **`crates/player/src/main.rs:214`**: Remover `AdbClient::new().unwrap_or_else(|_| AdbClient::new().unwrap())`. Armazenar `adb: Option<AdbClient>` (ou estado explícito de erro) e exibir banner recuperável com botão de nova tentativa quando ausente.
- **`crates/player/src/main.rs:403, 541-560`**: Substituir `find_scrcpy()` por `resolve_scrcpy_path_with(...)` verificando `SCRCPY_PATH`, `<exe_dir>`, `<exe_dir>\scrcpy\`, WinGet e `PATH`, retornando `Option<PathBuf>` e exibindo mensagem clara ao usuário em vez de exigir `winget install Genymobile.scrcpy`.
- **`scripts/fetch-scrcpy.ps1` + `installer.iss:31-37`**: Criar script PowerShell para baixar/extrair a release oficial Windows x64 do `Genymobile/scrcpy` para pasta de staging, e atualizar `[Files]` no `installer.iss` para incluir `{app}\scrcpy\*` sem depender de `PhoneMirror.apk` ou `.exe` versionados no Git.

### R2 — Pareamento Wi-Fi (Android 11+) e Segurança UDP na LAN
- **`crates/adb/src/lib.rs:246-430`**:
  - Adicionar `AdbClient::pair(&self, ip_port: &str, code: &str)` validando formato `ip:porta` e código de pareamento de 6 dígitos.
  - Implementar `hmac_sha256_hex`, `constant_time_eq`, geração de `nonce`/`session_token` aleatórios, `request_stream_authorization_with_pin`, `notify_pc_stopped_auth`, `check_phone_stopped_auth` e `verify_phone_stop_packet` validando `src_addr.ip()` (corrigindo os `recv_from` das linhas 387 e 422).
- **`crates/player/src/main.rs:174-192, 289-325, 470-507`**:
  - Na UI Wi-Fi, adicionar fluxo de **Parear Android 11+ (`adb pair ip:porta codigo`)** e **Conectar direto (`ip:porta`)** sem exigir UDP Companion quando o usuário usa apenas Depuração por Wi-Fi nativa do Android.
  - Para dispositivos descobertos via Companion (`state == "companion"`), exigir o **PIN de 6 dígitos** exibido no celular para executar `request_stream_authorization_with_pin`.
  - Validar `PHONEMIRROR_STOP` recebido na porta `45455` (`line 181`) com `verify_phone_stop_packet` usando a sessão ativa antes de encerrar o `scrcpy`.
  - Implementar reconexão automática limitada (ex.: até N tentativas com backoff curto quando o `scrcpy` cai inesperadamente sem parada intencional do PC ou do celular).
- **`android-companion/` (`LanProtocol.kt`, `DiscoveryEngine.kt`, `MainActivity.kt`)**:
  - Extrair `DiscoveryEngine` para `DiscoveryEngine.kt` e isolar criptografia + estado de sessão thread-safe (`synchronized`) em `LanProtocol.kt`.
  - Remover `enableManualStreaming` (`ScreenCaptureService.kt:92-100`, `MainActivity.kt:169-172`).
  - Exibir card **PIN de Segurança LAN** com PIN de 6 dígitos em fonte monoespaçada e botão `"🔄 Gerar Novo PIN"` em `MainActivity.kt`.
  - Propagar `nonce` e `session_token` em `onConnectionRequest`, `checkIntentForRequest()` e `showConnectionRequestDialog()`.

### R3 — Limpeza de Permissões e Serviços Legados no Android
- **`android-companion/app/src/main/AndroidManifest.xml:8-9, 28-44`**: Remover `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PROJECTION`, `.ScreenCaptureService` e `.InputAccessibilityService`.
- **Remoção de arquivos**: Deletar `ScreenCaptureService.kt`, `InputAccessibilityService.kt` e `res/xml/accessibility_service_config.xml`.
- **`android-companion/app/src/main/res/values/strings.xml:3`**: Remover `accessibility_service_description`.
- **`android-companion/app/src/main/java/com/phonemirror/companion/MainActivity.kt:200-217, 421-425`**: Remover `btnAccess` (`ACTION_ACCESSIBILITY_SETTINGS`) e reescrever `showPrivacyPolicyDialog()` para refletir ADB/`scrcpy`, descoberta LAN + PIN/HMAC-SHA256 e gravação MP4 local opcional no PC (sem menção a `MediaProjection` ou `InputAccessibilityService`).

### R4 — Controles de Mídia/Perfis na UI e Resiliência de Locks
- **`crates/player/src/lib.rs` + `crates/player/src/main.rs:34-37, 366-396, 483, 332, 594`**:
  - Extrair `ScrcpyLaunchConfig`, `QualityProfile` (`Competitivo` 120 FPS / 16 Mbps / 1920px, `Produtividade` 60 FPS / 8 Mbps / 1920px, `Economia` 30 FPS / 4 Mbps / 1280px), `VideoCodec` (`H264`, `H265`, `AV1`) e `build_scrcpy_args(serial, adb_path, config)` para módulo testável (`crates/player/src/lib.rs`).
  - Suportar controles na UI para Áudio (Android 11+, enviando `--no-audio` quando desativado), Gravar Tela em MP4 (`--record=<caminho>.mp4`), Codec (`--video-codec=h264|h265|av1`) e Perfis.
  - Substituir todos os `.lock().unwrap()` (`main.rs:390, 394, 483`) por `.lock().unwrap_or_else(|e| e.into_inner())`.
  - Remover `App::connect()` morto (`main.rs:332`) e corrigir warnings do `clippy` (ex.: número de argumentos em `centered_btn` na linha `594`).

### R5 — Higiene de Repositório, CI/CD e Documentação/Web
- **Workspace Rust (`Cargo.toml:5-9`, `crates/player/Cargo.toml:13-15`)**: Remover `protocol`, `media`, `input`, `transport`, `session` (diretórios, membros do workspace e dependências não usadas em `crates/player/Cargo.toml`).
- **Higiene Git (`.gitignore:8-9`)**: Remover rastreamento de `PhoneMirror.apk`, `PhoneMirror_Setup.exe` e `assets/scrcpy-server-v3.1`; atualizar `.gitignore` para ignorar `*.exe` (sem exceção `!PhoneMirror_Setup.exe`), `*.apk` e diretórios de staging.
- **GitHub Actions (`.github/workflows/ci.yml`, `.github/workflows/release.yml`)**:
  - `ci.yml`: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, build/testes Gradle do `android-companion`.
  - `release.yml`: compila `phone_mirror_gui.exe`, `android-companion` APK, executa `scripts/fetch-scrcpy.ps1`, compila `installer.iss` via `ISCC.exe` e publica artefatos na Release.
- **Documentação e Páginas Web (`README.md`, `index.html`, `politica-privacidade.html`)**: Remover referências a `winget`, binários no repositório, `MediaProjection` e `InputAccessibilityService`; documentar instalação via Releases, pareamento Wi-Fi Android 11+, PIN LAN, controles de áudio/MP4/codec/perfis e gravação estritamente local.

---

## 5. Estrutura de Arquivos Resultante

| Ação | Caminho | Milestone |
| :--- | :--- | :---: |
| Criar | `docs/IMPLEMENTATION_PLAN.md` | M1 |
| Criar | `android-companion/app/src/main/java/com/phonemirror/companion/LanProtocol.kt` | M1 |
| Criar | `android-companion/app/src/main/java/com/phonemirror/companion/DiscoveryEngine.kt` | M1 |
| Criar | `android-companion/app/src/test/java/com/phonemirror/companion/LanProtocolTest.kt` | M1 |
| Modificar | `android-companion/app/build.gradle.kts`, `AndroidManifest.xml`, `strings.xml`, `MainActivity.kt` | M1 |
| Remover | `ScreenCaptureService.kt`, `InputAccessibilityService.kt`, `res/xml/accessibility_service_config.xml` | M1 |
| Modificar | `Cargo.toml`, `crates/adb/src/lib.rs`, `crates/player/Cargo.toml` | M2 |
| Remover | `crates/protocol/`, `crates/media/`, `crates/input/`, `crates/transport/`, `crates/session/`, `assets/scrcpy-server-v3.1` | M2 |
| Criar / Modificar | `crates/player/src/lib.rs`, `crates/player/src/main.rs` | M3 |
| Criar | `scripts/fetch-scrcpy.ps1`, `.github/workflows/ci.yml`, `.github/workflows/release.yml` | M4 |
| Modificar / Remover | `installer.iss`, `.gitignore`, `PhoneMirror.apk` (untrack), `PhoneMirror_Setup.exe` (untrack) | M4 |
| Modificar | `README.md`, `index.html`, `politica-privacidade.html` | M5 |

---

## 6. Estratégia de Execução e Sequenciamento

1. **M1 (Android Companion & Plano — paralelo a M2)**: Criar `docs/IMPLEMENTATION_PLAN.md`, aplicar limpeza R3, implementar `LanProtocol.kt` + `DiscoveryEngine.kt` + `MainActivity.kt` (PIN UI) e validar com Gradle/JUnit.
2. **M2 (Núcleo Rust ADB & Limpeza de Workspace — paralelo a M1)**: Implementar resolução não-fatal de `adb`, `pair()`, HMAC-SHA256/UDP auth em `crates/adb`, remover as 5 crates não utilizadas e `assets/scrcpy-server-v3.1`.
3. **M3 (Player GUI, Controles e Resiliência — depende de M2)**: Atualizar `crates/player` (startup sem panic, resolução de `scrcpy`, UI de pareamento/PIN, reconexão automática, Áudio/MP4/Codecs/Perfis, mutexes resilientes e testes unitários).
4. **M4 (Instalador, Higiene Git e CI/CD — depende de M1–M3)**: Criar `scripts/fetch-scrcpy.ps1`, atualizar `installer.iss`, limpar rastreamento de binários e `.gitignore`, adicionar `.github/workflows/ci.yml` e `release.yml`.
5. **M5 (Docs, Web & Validação Playwright — depende de M1–M4)**: Sincronizar `README.md`, `index.html` e `politica-privacidade.html`; validar páginas com `playwright-cli`.
6. **E2E & Validação Final**: Executar suíte opaca E2E e checagem final de todos os critérios de aceite.

---

## 7. Critérios de Verificação e Gates

| Gate | Comando / Inspeção | Critério de Aprovação |
| :--- | :--- | :--- |
| **Android Build & Unit Tests** | `.\gradlew.bat clean assembleDebug testDebugUnitTest --no-daemon --console=plain` | Exit code `0`; todos os testes JUnit (`LanProtocolTest`) aprovados. |
| **Android Manifest Merge** | Inspeção de `android-companion/app/build/intermediates/merged_manifests/debug/processDebugManifest/AndroidManifest.xml` | Zero ocorrências de `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PROJECTION`, `ScreenCaptureService` e `InputAccessibilityService`. |
| **Rust Tests & Lint** | `cargo test --workspace` e `cargo clippy --workspace --all-targets -- -D warnings` | Exit code `0`; zero warnings/erros; testes de resolução de binários, `adb pair`, HMAC-SHA256/UDP, `build_scrcpy_args` e mutex poisoned passando. |
| **Instalador & Staging** | `pwsh -File scripts/fetch-scrcpy.ps1` + compilação `ISCC.exe installer.iss` | Gera instalador contendo `{app}\phone_mirror_gui.exe` e `{app}\scrcpy\*` sem depender de binários rastreados. |
| **Higiene Git** | `git ls-files *.exe *.apk` | Nenhuma saída (zero `.exe` ou `.apk` rastreados no índice Git). |
| **Web / Playwright** | `playwright-cli` em `index.html` e `politica-privacidade.html` | Renderização limpa, zero `console.error`/`pageerror`, zero links quebrados ou claims legados. |

---

## 8. Riscos Conhecidos e Mitigações

| Risco | Impacto | Mitigação |
| :--- | :--- | :--- |
| **Ambiente Gradle no Windows (`JAVA_HOME` / `ANDROID_HOME`)** | Build Android falha se variáveis de ambiente não apontarem para o JDK do Android Studio e SDK local. | Definir explicitamente `$env:JAVA_HOME` (ex.: `C:\Program Files\Android\Android Studio\jbr`) e `$env:ANDROID_HOME` nos scripts/documentação de build e no runner GitHub Actions (`actions/setup-java` + Android SDK). |
| **Dependência externa `playwright-cli` para validação web (M5)** | Verificação automatizada das páginas web falha se o Playwright/browsers não estiverem instalados localmente. | Instalar/validar `playwright-cli` e executar `npx playwright install` antes do gate M5; registrar explicitamente qualquer indisponibilidade de navegador no ambiente. |
| **Alteração de layout/URL em releases do `Genymobile/scrcpy`** | `scripts/fetch-scrcpy.ps1` pode quebrar se o padrão do arquivo `.zip` mudar no upstream. | Fixar versão testada do `scrcpy` com fallback explícito na API de releases do GitHub e validação de presença de `scrcpy.exe`, `scrcpy-server` e `adb.exe` após extração. |
| **APK de Release não assinado** | Sem keystore de produção no repositório, builds de CI geram APK debug/unsigned para sideload ou exigem secrets no GitHub. | Documentar geração de debug APK para testes/CI e uso de GitHub Secrets (`ANDROID_KEYSTORE_*`) no `release.yml` quando houver chave de assinatura configurada. |
| **Usuário sem app Companion (somente Depuração por Wi-Fi Android 11+)** | Fluxo antigo bloqueava qualquer `ip:port` na porta UDP `45454`, impedindo conexão direta via `adb pair` + `adb connect`. | Separar dispositivos descobertos pelo Companion (`state == "companion"`, que usam PIN + UDP auth) de dispositivos conectados diretamente via ADB (`adb pair` / `adb connect` sem exigir app Companion). |

---

## 9. Status de Execução (Dezembro de 2026)

| Milestone | Status | Evidência |
| :--- | :---: | :--- |
| **M1 — Android Companion + Plano** | Concluído | `AndroidManifest.xml` apenas com permissões de rede; `ScreenCaptureService`, `InputAccessibilityService` e config de acessibilidade removidos; `LanProtocol.kt` + `DiscoveryEngine.kt` + `LanProtocolTest.kt`; PIN de 6 dígitos na UI. |
| **M2 — Núcleo ADB + Segurança LAN** | Concluído | `crates/adb` com `pair()`, resolução não-fatal de `adb`, HMAC-SHA256, nonce/session token, IP pinning e STOP unicast; crates legadas e `assets/scrcpy-server-v3.1` removidos. |
| **M3 — Player GUI e Resiliência** | Concluído | UI com pareamento Android 11+, conexão direta, PIN, reconexão automática, perfis 30/60/120 FPS, codecs H.264/H.265/AV1, áudio, gravação MP4 e `lock_resilient`; testes em `crates/player/src/lib.rs`. |
| **M4 — Instalador, Higiene e CI/CD** | Concluído | `scripts/fetch-scrcpy.ps1` (scrcpy v5.0.1 com validação SHA256), `installer.iss` empacotando `{app}\scrcpy\*`, `*.exe`/`*.apk` fora do índice Git, `.github/workflows/ci.yml` e `release.yml`. |
| **M5 — Docs/Web + Playwright** | Concluído | `README.md`, `index.html` e `politica-privacidade.html` sincronizados; `tests/web/check-pages.mjs` valida console/pageerror, links locais e ausência de claims legados. |

### Gates executados localmente

- `cargo test --workspace` — 23 testes aprovados (17 ADB + 6 player).
- `cargo clippy --workspace --all-targets -- -D warnings` — sem warnings.
- Gradle `testDebugUnitTest assembleDebug` — 15 testes JUnit e APK debug gerados.
- `scripts/fetch-scrcpy.ps1` — SHA256 oficial validado (`b12a2c4e...`) e binários extraídos em `staging\scrcpy`.
- `tests/web/check-pages.mjs` — `index.html` e `politica-privacidade.html` sem erros de console/página e sem links locais quebrados.
- `git ls-files '*.exe' '*.apk'` — vazio.
