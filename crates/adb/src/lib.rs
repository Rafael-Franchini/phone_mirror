use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};
use thiserror::Error;
use tokio::process::Command;

pub const DISCOVERY_PORT: u16 = 45454;
pub const PC_NOTIFY_PORT: u16 = 45455;
const PAIR_TIMEOUT: Duration = Duration::from_secs(20);
const STREAM_AUTH_TIMEOUT: Duration = Duration::from_secs(25);
const PING_TIMEOUT: Duration = Duration::from_millis(200);

#[derive(Error, Debug)]
pub enum AdbError {
    #[error("ADB binário não encontrado")]
    NotFound,
    #[error("Parâmetro inválido: {0}")]
    InvalidInput(String),
    #[error("Erro de execução do ADB: {0}")]
    ProcessFailed(String),
    #[error("Erro de I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("Dispositivo não autorizado ou offline")]
    UnauthorizedOrOffline,
    #[error("PIN de pareamento inválido ou recusado pelo celular")]
    AuthFailed,
    #[error("Transmissão recusada no celular")]
    StreamRejected,
    #[error("Tempo esgotado aguardando confirmação no celular")]
    Timeout,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdbDevice {
    pub serial: String,
    pub state: String,
    pub model: Option<String>,
    pub is_wireless: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamAuthSession {
    pub target_ip: String,
    pub pin: String,
    pub session_token: String,
}

fn adb_candidate_names() -> &'static [&'static str] {
    if cfg!(windows) {
        &["adb.exe"]
    } else {
        &["adb", "adb.exe"]
    }
}

fn find_adb_in_dir(dir: &Path) -> Option<PathBuf> {
    for name in adb_candidate_names() {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn sorted_subdirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    dirs
}

/// Resolve o caminho do binário `adb` de forma determinística e sem fallback cego.
/// Ordem: `ADB_PATH` -> `<exe_dir>` & `<exe_dir>\scrcpy` -> WinGet `Genymobile.scrcpy*` -> Android SDK -> `PATH`.
pub fn resolve_adb_path_with(
    exe_dir: Option<&Path>,
    env_adb: Option<&Path>,
    winget_root: Option<&Path>,
    sdk_dirs: &[PathBuf],
    path_dirs: &[PathBuf],
) -> Result<PathBuf, AdbError> {
    // 1. Variável de ambiente ADB_PATH
    if let Some(p) = env_adb {
        if !p.as_os_str().is_empty() && p.is_file() {
            return Ok(p.to_path_buf());
        }
    }

    // 2. Diretório do executável (<exe_dir>\adb.exe e <exe_dir>\scrcpy\adb.exe)
    if let Some(dir) = exe_dir {
        if let Some(found) = find_adb_in_dir(dir) {
            return Ok(found);
        }
        if let Some(found) = find_adb_in_dir(&dir.join("scrcpy")) {
            return Ok(found);
        }
    }

    // 3. Pacote WinGet Genymobile.scrcpy* (varredura determinística de 1 nível)
    if let Some(root) = winget_root {
        let pkg_dirs: Vec<PathBuf> = sorted_subdirs(root)
            .into_iter()
            .filter(|p| {
                p.file_name()
                    .map(|n| n.to_string_lossy().starts_with("Genymobile.scrcpy"))
                    .unwrap_or(false)
            })
            .collect();

        for pkg in pkg_dirs {
            if let Some(found) = find_adb_in_dir(&pkg) {
                return Ok(found);
            }
            for sub in sorted_subdirs(&pkg) {
                if let Some(found) = find_adb_in_dir(&sub) {
                    return Ok(found);
                }
            }
        }
    }

    // 4. Diretórios do Android SDK (platform-tools)
    for sdk_root in sdk_dirs {
        if let Some(found) = find_adb_in_dir(&sdk_root.join("platform-tools")) {
            return Ok(found);
        }
    }

    // 5. Diretórios do PATH (verificando existência real em disco)
    for dir in path_dirs {
        if let Some(found) = find_adb_in_dir(dir) {
            return Ok(found);
        }
    }

    Err(AdbError::NotFound)
}

pub fn resolve_adb_path() -> Result<PathBuf, AdbError> {
    let env_adb = std::env::var_os("ADB_PATH")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));

    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);

    let winget_root = local_app_data
        .as_ref()
        .map(|l| l.join("Microsoft").join("WinGet").join("Packages"));

    let mut sdk_dirs = Vec::new();
    if let Some(l) = local_app_data {
        sdk_dirs.push(l.join("Android").join("Sdk"));
    }
    if let Some(android_home) = std::env::var_os("ANDROID_HOME").filter(|v| !v.is_empty()) {
        sdk_dirs.push(PathBuf::from(android_home));
    }

    let path_dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();

    resolve_adb_path_with(
        exe_dir.as_deref(),
        env_adb.as_deref(),
        winget_root.as_deref(),
        &sdk_dirs,
        &path_dirs,
    )
}

pub fn build_pair_args(ip_port: &str, code: &str) -> Result<Vec<String>, AdbError> {
    let addr = ip_port.trim();
    if addr.is_empty() || addr.chars().any(char::is_whitespace) || addr.starts_with('-') {
        return Err(AdbError::InvalidInput(
            "Endereço IP:porta inválido para pareamento.".into(),
        ));
    }

    let port_str = if let Some(rest) = addr.strip_prefix('[') {
        let Some((ipv6_str, port)) = rest.split_once("]:") else {
            return Err(AdbError::InvalidInput(
                "Endereço IPv6:porta inválido para pareamento.".into(),
            ));
        };
        if ipv6_str.parse::<Ipv6Addr>().is_err() {
            return Err(AdbError::InvalidInput(
                "Endereço IPv6 inválido para pareamento.".into(),
            ));
        }
        port
    } else {
        let Some((host, port)) = addr.rsplit_once(':') else {
            return Err(AdbError::InvalidInput(
                "Informe o endereço no formato IP:PORTA.".into(),
            ));
        };
        if host.is_empty() || host.contains(':') {
            return Err(AdbError::InvalidInput(
                "Host inválido para pareamento.".into(),
            ));
        }
        let valid_host = host.parse::<Ipv4Addr>().is_ok()
            || (host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
                && !host.starts_with('.')
                && !host.ends_with('.')
                && !host.starts_with('-'));
        if !valid_host {
            return Err(AdbError::InvalidInput(
                "Host inválido para pareamento.".into(),
            ));
        }
        port
    };

    let port: u16 = port_str
        .parse()
        .map_err(|_| AdbError::InvalidInput("Porta de pareamento inválida.".into()))?;
    if port == 0 {
        return Err(AdbError::InvalidInput(
            "A porta de pareamento deve estar entre 1 e 65535.".into(),
        ));
    }

    let pairing_code = code.trim();
    if pairing_code.is_empty()
        || pairing_code.chars().any(char::is_whitespace)
        || pairing_code.starts_with('-')
        || !pairing_code.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return Err(AdbError::InvalidInput(
            "Código de pareamento inválido.".into(),
        ));
    }

    Ok(vec![
        "pair".to_string(),
        addr.to_string(),
        pairing_code.to_string(),
    ])
}

pub fn parse_pair_output(success: bool, stdout: &str, stderr: &str) -> Result<String, AdbError> {
    let out = stdout.trim();
    let err = stderr.trim();
    let out_lower = out.to_ascii_lowercase();

    if success && out_lower.contains("successfully paired") && !out_lower.contains("failed") {
        return Ok(out.to_string());
    }

    let msg = if !err.is_empty() {
        err
    } else if !out.is_empty() {
        out
    } else {
        "Falha no pareamento ADB."
    };
    Err(AdbError::ProcessFailed(msg.to_string()))
}

#[derive(Clone, Debug)]
pub struct AdbClient {
    adb_path: PathBuf,
}

impl AdbClient {
    pub fn new() -> Result<Self, AdbError> {
        Ok(Self {
            adb_path: resolve_adb_path()?,
        })
    }

    pub fn from_path(adb_path: PathBuf) -> Self {
        Self { adb_path }
    }

    fn cmd(&self) -> Command {
        let mut c = Command::new(&self.adb_path);
        #[cfg(windows)]
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        c
    }

    pub fn with_path_str(&self) -> String {
        self.adb_path.to_string_lossy().to_string()
    }

    pub fn get_adb_path(&self) -> &Path {
        &self.adb_path
    }

    pub async fn push(&self, serial: Option<&str>, src: &Path, dst: &str) -> Result<(), AdbError> {
        let mut cmd = self.cmd();
        if let Some(s) = serial {
            cmd.arg("-s").arg(s);
        }
        cmd.arg("push").arg(src).arg(dst);

        let output = cmd.output().await?;
        if !output.status.success() {
            return Err(AdbError::ProcessFailed(
                String::from_utf8_lossy(&output.stderr).to_string(),
            ));
        }
        Ok(())
    }

    pub async fn list_devices(&self) -> Result<Vec<AdbDevice>, AdbError> {
        let mut cmd = self.cmd();
        cmd.arg("devices").arg("-l");

        let output = cmd.output().await?;
        if !output.status.success() {
            return Err(AdbError::ProcessFailed(
                String::from_utf8_lossy(&output.stderr).to_string(),
            ));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let mut devices = Vec::new();

        for line in stdout.lines() {
            let line = line.trim();
            if line.is_empty()
                || line.starts_with("List of devices")
                || line.starts_with("* daemon")
            {
                continue;
            }

            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                let serial = parts[0].to_string();
                let state = parts[1].to_string();
                let is_wireless = serial.contains(':');

                let mut model = None;
                for part in &parts[2..] {
                    if let Some(m) = part.strip_prefix("model:") {
                        model = Some(m.to_string());
                        break;
                    }
                }

                devices.push(AdbDevice {
                    serial,
                    state,
                    model,
                    is_wireless,
                });
            }
        }

        // Busca o nome amigável do aparelho (ex: "Galaxy S23") nos aparelhos já conectados
        for dev in &mut devices {
            if dev.state == "device" {
                if let Ok(Some(friendly)) = self.get_friendly_name(&dev.serial).await {
                    dev.model = Some(friendly);
                }
            }
        }

        Ok(devices)
    }

    pub async fn get_friendly_name(&self, serial: &str) -> Result<Option<String>, AdbError> {
        let mut cmd = self.cmd();
        cmd.arg("-s")
            .arg(serial)
            .arg("shell")
            .arg("settings get global device_name");
        if let Ok(out) = cmd.output().await {
            if out.status.success() {
                let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !name.is_empty() && name != "null" {
                    return Ok(Some(name));
                }
            }
        }
        Ok(None)
    }

    /// Faz varredura na rede Wi-Fi procurando aparelhos rodando o app PhoneMirror.
    pub async fn scan_wifi_companions(&self) -> Vec<AdbDevice> {
        tokio::task::spawn_blocking(scan_udp_companions_blocking)
            .await
            .unwrap_or_default()
    }

    pub async fn enable_tcpip(&self, serial: Option<&str>, port: u16) -> Result<String, AdbError> {
        let mut cmd = self.cmd();
        if let Some(s) = serial {
            cmd.arg("-s").arg(s);
        }
        cmd.arg("tcpip").arg(port.to_string());

        let output = cmd.output().await?;
        let msg = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(AdbError::ProcessFailed(if err.is_empty() {
                msg
            } else {
                err
            }));
        }
        Ok(msg)
    }

    pub async fn connect_tcp(&self, ip: &str, port: u16) -> Result<String, AdbError> {
        let mut cmd = self.cmd();
        let target = format!("{}:{}", ip.trim(), port);
        cmd.arg("connect").arg(&target);

        let output = cmd.output().await?;
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

        if !output.status.success()
            || stdout.contains("failed")
            || stdout.contains("unable to connect")
        {
            return Err(AdbError::ProcessFailed(if stderr.is_empty() {
                stdout
            } else {
                stderr
            }));
        }

        Ok(stdout)
    }

    pub async fn pair(&self, ip_port: &str, code: &str) -> Result<String, AdbError> {
        let args = build_pair_args(ip_port, code)?;
        let mut cmd = self.cmd();
        cmd.args(&args).stdin(Stdio::null());

        let output = tokio::time::timeout(PAIR_TIMEOUT, cmd.output())
            .await
            .map_err(|_| AdbError::Timeout)??;

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        parse_pair_output(output.status.success(), &stdout, &stderr)
    }

    pub fn request_stream_authorization_with_pin(
        &self,
        target_ip: &str,
        pin: &str,
    ) -> Result<StreamAuthSession, AdbError> {
        request_stream_authorization_with_pin(target_ip, pin)
    }

    pub fn notify_pc_stopped_auth(session: &StreamAuthSession) {
        notify_pc_stopped_auth(session);
    }

    pub fn check_phone_stopped_auth(session: &StreamAuthSession) -> bool {
        check_phone_stopped_auth(session)
    }

    pub async fn disconnect(&self, target: &str) -> Result<String, AdbError> {
        let mut cmd = self.cmd();
        cmd.arg("disconnect").arg(target.trim());

        let output = cmd.output().await?;
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Ok(stdout)
    }

    pub async fn get_device_ip(&self, serial: Option<&str>) -> Result<Option<String>, AdbError> {
        let mut cmd = self.cmd();
        if let Some(s) = serial {
            cmd.arg("-s").arg(s);
        }
        cmd.arg("shell").arg("ip").arg("route");

        let output = cmd.output().await?;
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            for line in stdout.lines() {
                // Ex: "192.168.1.0/24 dev wlan0 proto kernel scope link src 192.168.1.110"
                if line.contains("wlan0") && line.contains("src ") {
                    if let Some(idx) = line.find("src ") {
                        let rest = &line[idx + 4..].trim();
                        let ip = rest.split_whitespace().next().unwrap_or("");
                        if !ip.is_empty() {
                            return Ok(Some(ip.to_string()));
                        }
                    }
                }
            }
        }
        Ok(None)
    }
}

pub fn sanitize_packet_field(s: &str) -> String {
    s.chars()
        .filter(|&c| c != '|' && c != '\r' && c != '\n')
        .collect::<String>()
        .trim()
        .to_string()
}

fn sha256(data: &[u8]) -> [u8; 32] {
    const H_INIT: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];
    const K: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((data.len() + 9).div_ceil(64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut h = H_INIT;
    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (dst, bytes) in w[..16].iter_mut().zip(chunk.as_chunks::<4>().0) {
            *dst = u32::from_be_bytes(*bytes);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn to_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn hmac_sha256_hex(key: &[u8], msg: &[u8]) -> String {
    let mut key_block = [0u8; 64];
    if key.len() > 64 {
        let hashed = sha256(key);
        key_block[..32].copy_from_slice(&hashed);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }

    let mut inner = Vec::with_capacity(64 + msg.len());
    for kb in key_block {
        inner.push(kb ^ 0x36);
    }
    inner.extend_from_slice(msg);
    let inner_hash = sha256(&inner);

    let mut outer = Vec::with_capacity(64 + 32);
    for kb in key_block {
        outer.push(kb ^ 0x5c);
    }
    outer.extend_from_slice(&inner_hash);
    to_hex_lower(&sha256(&outer))
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    std::hint::black_box(diff) == 0
}

#[cfg(windows)]
fn random_bytes_16() -> Result<[u8; 16], AdbError> {
    const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;
    #[link(name = "bcrypt")]
    extern "system" {
        fn BCryptGenRandom(
            h_algorithm: *mut std::ffi::c_void,
            pb_buffer: *mut u8,
            cb_buffer: u32,
            dw_flags: u32,
        ) -> i32;
    }

    let mut buf = [0u8; 16];
    // SAFETY: `buf` points to 16 writable bytes and `BCRYPT_USE_SYSTEM_PREFERRED_RNG` accepts null handle.
    let status = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            buf.as_mut_ptr(),
            buf.len() as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status != 0 {
        return Err(AdbError::Io(std::io::Error::other(format!(
            "BCryptGenRandom falhou com status 0x{:08x}",
            status
        ))));
    }
    Ok(buf)
}

#[cfg(unix)]
fn random_bytes_16() -> Result<[u8; 16], AdbError> {
    use std::io::Read;
    let mut file = std::fs::File::open("/dev/urandom")?;
    let mut buf = [0u8; 16];
    file.read_exact(&mut buf)?;
    Ok(buf)
}

fn random_hex_16() -> Result<String, AdbError> {
    Ok(to_hex_lower(&random_bytes_16()?))
}

fn validate_pin(pin: &str) -> Result<&str, AdbError> {
    let trimmed = pin.trim();
    if trimmed.len() == 6 && trimmed.bytes().all(|b| b.is_ascii_digit()) {
        Ok(trimmed)
    } else {
        Err(AdbError::InvalidInput(
            "O PIN de pareamento deve conter 6 dígitos numéricos.".into(),
        ))
    }
}

pub fn validate_stream_auth_reply(
    text: &str,
    src_ip: IpAddr,
    expected_ip: IpAddr,
    pin: &str,
    nonce: &str,
    session_token: &str,
) -> Option<Result<bool, AdbError>> {
    if src_ip != expected_ip {
        return None;
    }
    let parts: Vec<&str> = text.trim().split('|').collect();
    match parts.as_slice() {
        ["PHONEMIRROR_AUTH_FAILED", n] if *n == nonce => Some(Err(AdbError::AuthFailed)),
        ["PHONEMIRROR_ACCEPT", n, resp_sig] if *n == nonce => {
            let expected_sig = hmac_sha256_hex(
                pin.as_bytes(),
                format!("ACCEPT|{}|{}", nonce, session_token).as_bytes(),
            );
            if constant_time_eq(expected_sig.as_bytes(), resp_sig.as_bytes()) {
                Some(Ok(true))
            } else {
                None
            }
        }
        ["PHONEMIRROR_REJECT", n, resp_sig] if *n == nonce => {
            let expected_sig = hmac_sha256_hex(
                pin.as_bytes(),
                format!("REJECT|{}|{}", nonce, session_token).as_bytes(),
            );
            if constant_time_eq(expected_sig.as_bytes(), resp_sig.as_bytes()) {
                Some(Ok(false))
            } else {
                None
            }
        }
        _ => None,
    }
}

pub fn request_stream_authorization_with_pin_to(
    target: SocketAddr,
    pin: &str,
    timeout: Duration,
) -> Result<StreamAuthSession, AdbError> {
    let valid_pin = validate_pin(pin)?;
    let bind_addr = if target.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    };
    let sock = UdpSocket::bind(bind_addr)?;

    let nonce = random_hex_16()?;
    let session_token = random_hex_16()?;
    let raw_pc = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".into());
    let sanitized_pc = sanitize_packet_field(&raw_pc);
    let pc_name = if sanitized_pc.is_empty() {
        "PC".to_string()
    } else {
        sanitized_pc
    };

    let sig = hmac_sha256_hex(
        valid_pin.as_bytes(),
        format!("REQ|{}|{}|{}", pc_name, nonce, session_token).as_bytes(),
    );
    let req = format!(
        "PHONEMIRROR_REQUEST_STREAM|{}|{}|{}|{}",
        pc_name, nonce, session_token, sig
    );

    let deadline = Instant::now() + timeout;
    let mut last_send: Option<Instant> = None;
    let mut buf = [0u8; 512];

    loop {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        if last_send.is_none_or(|t| now.duration_since(t) >= Duration::from_millis(450)) {
            let _ = sock.send_to(req.as_bytes(), target);
            last_send = Some(now);
        }

        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        let _ = sock.set_read_timeout(Some(remaining.min(Duration::from_millis(200))));

        if let Ok((len, src_addr)) = sock.recv_from(&mut buf) {
            if let Ok(text) = std::str::from_utf8(&buf[..len]) {
                if let Some(decision) = validate_stream_auth_reply(
                    text,
                    src_addr.ip(),
                    target.ip(),
                    valid_pin,
                    &nonce,
                    &session_token,
                ) {
                    return match decision? {
                        true => Ok(StreamAuthSession {
                            target_ip: target.ip().to_string(),
                            pin: valid_pin.to_string(),
                            session_token,
                        }),
                        false => Err(AdbError::StreamRejected),
                    };
                }
            }
        }
    }

    Err(AdbError::Timeout)
}

pub fn request_stream_authorization_with_pin(
    target_ip: &str,
    pin: &str,
) -> Result<StreamAuthSession, AdbError> {
    let ip: IpAddr = target_ip
        .trim()
        .parse()
        .map_err(|_| AdbError::InvalidInput("Endereço IP do celular inválido.".into()))?;
    request_stream_authorization_with_pin_to(
        SocketAddr::new(ip, DISCOVERY_PORT),
        pin,
        STREAM_AUTH_TIMEOUT,
    )
}

pub fn notify_pc_stopped_auth_to(target: SocketAddr, session: &StreamAuthSession) {
    let Ok(valid_pin) = validate_pin(&session.pin) else {
        return;
    };
    let Ok(nonce) = random_hex_16() else {
        return;
    };
    let bind_addr = if target.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    };
    let Ok(sock) = UdpSocket::bind(bind_addr) else {
        return;
    };
    let sig = hmac_sha256_hex(
        valid_pin.as_bytes(),
        format!("PC_STOP|{}|{}", session.session_token, nonce).as_bytes(),
    );
    let msg = format!(
        "PHONEMIRROR_PC_STOP|{}|{}|{}",
        session.session_token, nonce, sig
    );
    let _ = sock.send_to(msg.as_bytes(), target);
}

pub fn notify_pc_stopped_auth(session: &StreamAuthSession) {
    if let Ok(ip) = session.target_ip.trim().parse::<IpAddr>() {
        notify_pc_stopped_auth_to(SocketAddr::new(ip, DISCOVERY_PORT), session);
    }
}

pub fn validate_ping_reply(
    text: &str,
    src_ip: IpAddr,
    expected_ip: IpAddr,
    session: &StreamAuthSession,
    nonce: &str,
) -> Option<bool> {
    if src_ip != expected_ip {
        return None;
    }
    let parts: Vec<&str> = text.trim().split('|').collect();
    match parts.as_slice() {
        ["PHONEMIRROR_STOP", n, resp_sig] if *n == nonce => {
            let expected = hmac_sha256_hex(
                session.pin.as_bytes(),
                format!("STOP|{}|{}", session.session_token, nonce).as_bytes(),
            );
            if constant_time_eq(expected.as_bytes(), resp_sig.as_bytes()) {
                Some(true)
            } else {
                None
            }
        }
        ["PHONEMIRROR_OK", n, resp_sig] if *n == nonce => {
            let expected = hmac_sha256_hex(
                session.pin.as_bytes(),
                format!("OK|{}|{}", session.session_token, nonce).as_bytes(),
            );
            if constant_time_eq(expected.as_bytes(), resp_sig.as_bytes()) {
                Some(false)
            } else {
                None
            }
        }
        _ => None,
    }
}

pub fn check_phone_stopped_auth_to(
    target: SocketAddr,
    session: &StreamAuthSession,
    timeout: Duration,
) -> bool {
    let Ok(valid_pin) = validate_pin(&session.pin) else {
        return false;
    };
    let Ok(nonce) = random_hex_16() else {
        return false;
    };
    let bind_addr = if target.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    };
    let Ok(sock) = UdpSocket::bind(bind_addr) else {
        return false;
    };

    let sig = hmac_sha256_hex(
        valid_pin.as_bytes(),
        format!("PING|{}|{}", session.session_token, nonce).as_bytes(),
    );
    let msg = format!(
        "PHONEMIRROR_PING|{}|{}|{}",
        session.session_token, nonce, sig
    );
    if sock.send_to(msg.as_bytes(), target).is_err() {
        return false;
    }

    let deadline = Instant::now() + timeout;
    let mut buf = [0u8; 512];
    while Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        let _ = sock.set_read_timeout(Some(remaining));
        match sock.recv_from(&mut buf) {
            Ok((len, src_addr)) => {
                if let Ok(text) = std::str::from_utf8(&buf[..len]) {
                    if let Some(stopped) =
                        validate_ping_reply(text, src_addr.ip(), target.ip(), session, &nonce)
                    {
                        return stopped;
                    }
                }
            }
            Err(_) => {
                if Instant::now() >= deadline {
                    break;
                }
            }
        }
    }
    false
}

pub fn check_phone_stopped_auth(session: &StreamAuthSession) -> bool {
    let Ok(ip) = session.target_ip.trim().parse::<IpAddr>() else {
        return false;
    };
    check_phone_stopped_auth_to(SocketAddr::new(ip, DISCOVERY_PORT), session, PING_TIMEOUT)
}

pub fn verify_phone_stop_packet(packet: &str, src_ip: IpAddr, session: &StreamAuthSession) -> bool {
    let Ok(expected_ip) = session.target_ip.trim().parse::<IpAddr>() else {
        return false;
    };
    if src_ip != expected_ip {
        return false;
    }
    let parts: Vec<&str> = packet.trim().split('|').collect();
    if parts.len() != 5 || parts[0] != "PHONEMIRROR_STOP" || parts[3].is_empty() {
        return false;
    }
    let expected_sig = hmac_sha256_hex(
        session.pin.as_bytes(),
        format!("STOP|{}|{}", session.session_token, parts[3]).as_bytes(),
    );
    constant_time_eq(expected_sig.as_bytes(), parts[4].as_bytes())
}

pub fn parse_companion_packet(msg: &str, fallback_ip: Ipv4Addr) -> Option<AdbDevice> {
    let line = msg.trim();
    if !line.starts_with("PHONEMIRROR_HERE|") {
        return None;
    }
    let parts: Vec<&str> = line.split('|').collect();
    if parts.len() < 4 {
        return None;
    }
    let name = sanitize_packet_field(parts[1]);
    let ip_str = parts[2].trim();
    let port: u16 = parts[3]
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|&p| p > 0)
        .unwrap_or(5555);
    let ip = if ip_str.is_empty() || ip_str == "0.0.0.0" {
        fallback_ip.to_string()
    } else if let Ok(parsed) = ip_str.parse::<Ipv4Addr>() {
        parsed.to_string()
    } else {
        fallback_ip.to_string()
    };

    Some(AdbDevice {
        serial: format!("{}:{}", ip, port),
        state: "companion".to_string(),
        model: Some(if name.is_empty() {
            "Android (PhoneMirror)".to_string()
        } else {
            name
        }),
        is_wireless: true,
    })
}

fn local_ipv4_prefixes() -> Vec<[u8; 3]> {
    let mut prefixes = Vec::new();

    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(SocketAddr::V4(local)) = sock.local_addr() {
                let oct = local.ip().octets();
                if oct[0] != 127 {
                    prefixes.push([oct[0], oct[1], oct[2]]);
                }
            }
        }
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = std::process::Command::new("ipconfig");
        cmd.creation_flags(0x0800_0000);
        if let Ok(out) = cmd.output() {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                if line.contains("IPv4") {
                    if let Some(colon) = line.rfind(':') {
                        let ip_part = line[colon + 1..].trim();
                        if let Ok(ip) = ip_part.parse::<Ipv4Addr>() {
                            let oct = ip.octets();
                            if oct[0] != 127 && oct[0] != 169 {
                                let p = [oct[0], oct[1], oct[2]];
                                if !prefixes.contains(&p) {
                                    prefixes.push(p);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    prefixes
}

pub fn scan_udp_companions_blocking() -> Vec<AdbDevice> {
    let mut found: HashMap<String, AdbDevice> = HashMap::new();
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
        return Vec::new();
    };
    let _ = sock.set_broadcast(true);
    let _ = sock.set_read_timeout(Some(Duration::from_millis(80)));

    let probe = b"PHONEMIRROR_DISCOVER";
    let _ = sock.send_to(
        probe,
        SocketAddrV4::new(Ipv4Addr::BROADCAST, DISCOVERY_PORT),
    );

    let prefixes = local_ipv4_prefixes();
    for p in &prefixes {
        let bcast = Ipv4Addr::new(p[0], p[1], p[2], 255);
        let _ = sock.send_to(probe, SocketAddrV4::new(bcast, DISCOVERY_PORT));
        for host in 1..=254u8 {
            let target = Ipv4Addr::new(p[0], p[1], p[2], host);
            let _ = sock.send_to(probe, SocketAddrV4::new(target, DISCOVERY_PORT));
        }
    }

    let deadline = Instant::now() + Duration::from_millis(400);
    let mut buf = [0u8; 512];
    while Instant::now() < deadline {
        match sock.recv_from(&mut buf) {
            Ok((len, SocketAddr::V4(src))) => {
                if let Ok(text) = std::str::from_utf8(&buf[..len]) {
                    if let Some(dev) = parse_companion_packet(text, *src.ip()) {
                        found.insert(dev.serial.clone(), dev);
                    }
                }
            }
            Ok(_) => {}
            Err(_) => {
                if Instant::now() >= deadline {
                    break;
                }
            }
        }
    }

    found.into_values().collect()
}

/// Pede permissão ao aplicativo no celular para iniciar a transmissão de tela.
/// Retorna `Ok(true)` se o usuário aceitou no celular, `Ok(false)` se recusou, ou `Err` em timeout.
pub fn request_stream_authorization_blocking(ip: &str) -> Result<bool, String> {
    let Ok(target_ip) = ip.trim().parse::<Ipv4Addr>() else {
        return Err("Endereço IP do celular inválido.".into());
    };
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
        return Err("Falha ao abrir canal de autorização UDP.".into());
    };
    let _ = sock.set_read_timeout(Some(Duration::from_millis(200)));

    let pc_name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".into());
    let req = format!("PHONEMIRROR_REQUEST_STREAM|{}", pc_name);
    let dest = SocketAddrV4::new(target_ip, DISCOVERY_PORT);

    let deadline = Instant::now() + Duration::from_secs(25);
    let mut last_send = Instant::now() - Duration::from_secs(5);
    let mut buf = [0u8; 256];

    while Instant::now() < deadline {
        if last_send.elapsed() >= Duration::from_millis(450) {
            let _ = sock.send_to(req.as_bytes(), dest);
            last_send = Instant::now();
        }
        if let Ok((len, _)) = sock.recv_from(&mut buf) {
            if let Ok(text) = std::str::from_utf8(&buf[..len]) {
                let msg = text.trim();
                if msg.starts_with("PHONEMIRROR_ACCEPT") {
                    return Ok(true);
                } else if msg.starts_with("PHONEMIRROR_REJECT") {
                    return Ok(false);
                }
            }
        }
    }

    Err("Tempo esgotado aguardando você aceitar a transmissão na tela do celular.".into())
}

pub fn notify_pc_stopped(ip: &str) {
    if let Ok(target_ip) = ip.trim().parse::<Ipv4Addr>() {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            let dest = SocketAddrV4::new(target_ip, DISCOVERY_PORT);
            let _ = sock.send_to(b"PHONEMIRROR_PC_STOP", dest);
        }
    }
}

pub fn check_phone_stopped_blocking(ip: &str) -> bool {
    let Ok(target_ip) = ip.trim().parse::<Ipv4Addr>() else {
        return false;
    };
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
        return false;
    };
    let _ = sock.set_read_timeout(Some(Duration::from_millis(200)));
    let dest = SocketAddrV4::new(target_ip, DISCOVERY_PORT);
    let _ = sock.send_to(b"PHONEMIRROR_PING", dest);
    let mut buf = [0u8; 128];
    if let Ok((len, _)) = sock.recv_from(&mut buf) {
        if let Ok(text) = std::str::from_utf8(&buf[..len]) {
            if text.trim().starts_with("PHONEMIRROR_STOP") {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let id = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "phone_mirror_adb_{}_{}_{}",
                label,
                std::process::id(),
                id
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn create_dummy_adb(dir: &Path) -> PathBuf {
        std::fs::create_dir_all(dir).expect("create parent dir");
        let name = if cfg!(windows) { "adb.exe" } else { "adb" };
        let file_path = dir.join(name);
        std::fs::write(&file_path, b"dummy").expect("write dummy adb");
        file_path
    }

    #[test]
    fn resolve_adb_prefers_env_adb_over_all() {
        let tmp = TempDir::new("env");
        let env_file = create_dummy_adb(&tmp.path().join("env_bin"));
        let exe_dir = tmp.path().join("exe");
        create_dummy_adb(&exe_dir);
        let winget_root = tmp.path().join("winget");
        create_dummy_adb(&winget_root.join("Genymobile.scrcpy_test").join("v1"));
        let sdk_root = tmp.path().join("sdk");
        create_dummy_adb(&sdk_root.join("platform-tools"));
        let path_dir = tmp.path().join("path");
        create_dummy_adb(&path_dir);

        let resolved = resolve_adb_path_with(
            Some(&exe_dir),
            Some(&env_file),
            Some(&winget_root),
            &[sdk_root],
            &[path_dir],
        )
        .expect("env adb should resolve");

        assert_eq!(resolved, env_file);
    }

    #[test]
    fn resolve_adb_skips_missing_or_dir_env_adb() {
        let tmp = TempDir::new("env_skip");
        let env_dir = tmp.path().join("env_is_dir");
        std::fs::create_dir_all(&env_dir).expect("mkdir");
        let exe_dir = tmp.path().join("exe");
        let exe_adb = create_dummy_adb(&exe_dir);

        let from_dir = resolve_adb_path_with(Some(&exe_dir), Some(&env_dir), None, &[], &[])
            .expect("should skip directory env_adb and pick exe_dir");
        assert_eq!(from_dir, exe_adb);

        let missing = tmp.path().join("does_not_exist.exe");
        let from_missing = resolve_adb_path_with(Some(&exe_dir), Some(&missing), None, &[], &[])
            .expect("should skip missing env_adb and pick exe_dir");
        assert_eq!(from_missing, exe_adb);
    }

    #[test]
    fn resolve_adb_prefers_exe_dir_then_exe_scrcpy_subdir() {
        let tmp = TempDir::new("exe_prio");
        let exe_dir = tmp.path().join("app");
        let scrcpy_adb = create_dummy_adb(&exe_dir.join("scrcpy"));
        let winget_root = tmp.path().join("winget");
        create_dummy_adb(&winget_root.join("Genymobile.scrcpy_abc").join("v1"));

        let from_scrcpy_sub =
            resolve_adb_path_with(Some(&exe_dir), None, Some(&winget_root), &[], &[])
                .expect("should prefer exe_dir/scrcpy over winget");
        assert_eq!(from_scrcpy_sub, scrcpy_adb);

        let direct_adb = create_dummy_adb(&exe_dir);
        let from_exe_root =
            resolve_adb_path_with(Some(&exe_dir), None, Some(&winget_root), &[], &[])
                .expect("should prefer exe_dir/adb over exe_dir/scrcpy/adb");
        assert_eq!(from_exe_root, direct_adb);
    }

    #[test]
    fn resolve_adb_scans_winget_dynamic_version_subdir() {
        let tmp = TempDir::new("winget");
        let winget_root = tmp.path().join("Packages");
        let winget_adb = create_dummy_adb(
            &winget_root
                .join("Genymobile.scrcpy_abc")
                .join("scrcpy-win64-v9.9.9"),
        );
        let sdk_root = tmp.path().join("sdk");
        create_dummy_adb(&sdk_root.join("platform-tools"));
        let path_dir = tmp.path().join("path");
        create_dummy_adb(&path_dir);

        let resolved =
            resolve_adb_path_with(None, None, Some(&winget_root), &[sdk_root], &[path_dir])
                .expect("should resolve inside dynamic winget subdir");
        assert_eq!(resolved, winget_adb);
    }

    #[test]
    fn resolve_adb_checks_sdk_before_path_and_returns_not_found() {
        let tmp = TempDir::new("sdk_path");
        let sdk_root = tmp.path().join("sdk");
        let sdk_adb = create_dummy_adb(&sdk_root.join("platform-tools"));
        let path_dir = tmp.path().join("path");
        let path_adb = create_dummy_adb(&path_dir);

        let from_sdk = resolve_adb_path_with(
            None,
            None,
            None,
            &[sdk_root],
            std::slice::from_ref(&path_dir),
        )
        .expect("sdk should win over path");
        assert_eq!(from_sdk, sdk_adb);

        let from_path = resolve_adb_path_with(None, None, None, &[], &[path_dir])
            .expect("path fallback should work");
        assert_eq!(from_path, path_adb);

        let empty_dir = tmp.path().join("empty");
        std::fs::create_dir_all(&empty_dir).expect("mkdir");
        let err = resolve_adb_path_with(
            Some(&empty_dir),
            None,
            Some(&empty_dir),
            std::slice::from_ref(&empty_dir),
            std::slice::from_ref(&empty_dir),
        )
        .expect_err("missing adb must return NotFound");
        assert!(matches!(err, AdbError::NotFound));
    }

    #[test]
    fn build_pair_args_validates_ip_port_and_code() {
        assert_eq!(
            build_pair_args(" 192.168.1.50:37123 ", " 482910 ").unwrap(),
            vec!["pair", "192.168.1.50:37123", "482910"]
        );
        assert_eq!(
            build_pair_args("[::1]:40001", "123456").unwrap(),
            vec!["pair", "[::1]:40001", "123456"]
        );

        for (addr, code) in [
            ("", "123456"),
            ("192.168.1.50", "123456"),
            ("192.168.1.50:0", "123456"),
            ("192.168.1.50:65536", "123456"),
            ("192.168.1.50:37123 extra", "123456"),
            ("-s 192.168.1.50:37123", "123456"),
            ("192.168.1.50:37123", ""),
            ("192.168.1.50:37123", "12 34"),
            ("192.168.1.50:37123", "-v"),
            ("192.168.1.50:37123", "123|456"),
        ] {
            assert!(
                matches!(build_pair_args(addr, code), Err(AdbError::InvalidInput(_))),
                "expected InvalidInput for ({:?}, {:?})",
                addr,
                code
            );
        }
    }

    #[test]
    fn parse_pair_output_handles_success_and_silent_failures() {
        let ok = parse_pair_output(
            true,
            "Successfully paired to 192.168.1.50:37123 [guid=adb-123]\n",
            "",
        )
        .expect("should succeed");
        assert!(ok.contains("Successfully paired"));

        let silent_fail = parse_pair_output(true, "Failed: Wrong pairing code", "")
            .expect_err("silent failure must return error");
        assert!(matches!(silent_fail, AdbError::ProcessFailed(msg) if msg.contains("Failed")));

        let stderr_fail = parse_pair_output(false, "", "error: protocol fault")
            .expect_err("stderr failure must return error");
        assert!(
            matches!(stderr_fail, AdbError::ProcessFailed(msg) if msg.contains("protocol fault"))
        );
    }

    #[test]
    fn hmac_sha256_rfc4231_vectors() {
        // Test Case 1: Key = 0x0b * 20, Data = "Hi There"
        let key1 = [0x0bu8; 20];
        assert_eq!(
            hmac_sha256_hex(&key1, b"Hi There"),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );

        // Test Case 2: Key = "Jefe", Data = "what do ya want for nothing?"
        assert_eq!(
            hmac_sha256_hex(b"Jefe", b"what do ya want for nothing?"),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );

        // Test Case 6: Long key (> 64 bytes): Key = 0xaa * 131
        let key6 = [0xaau8; 131];
        assert_eq!(
            hmac_sha256_hex(
                &key6,
                b"Test Using Larger Than Block-Size Key - Hash Key First"
            ),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    #[test]
    fn constant_time_eq_and_sanitization_and_rng() {
        assert!(constant_time_eq(b"abcdef", b"abcdef"));
        assert!(!constant_time_eq(b"abcdef", b"abcdeg"));
        assert!(!constant_time_eq(b"abcdef", b"abcde"));

        assert_eq!(sanitize_packet_field("  My|PC\r\nName  "), "MyPCName");

        let r1 = random_hex_16().expect("rng 1");
        let r2 = random_hex_16().expect("rng 2");
        assert_eq!(r1.len(), 32);
        assert_eq!(r2.len(), 32);
        assert!(r1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        assert_ne!(r1, r2);
    }

    #[test]
    fn udp_auth_loopback_accepts_valid_pin() {
        let server = UdpSocket::bind("127.0.0.1:0").expect("bind server");
        let server_addr = server.local_addr().unwrap();
        let pin = "482910";

        let handle = std::thread::spawn(move || {
            let mut buf = [0u8; 512];
            let (len, src) = server.recv_from(&mut buf).expect("recv req");
            let msg = std::str::from_utf8(&buf[..len]).unwrap();
            let parts: Vec<&str> = msg.split('|').collect();
            assert_eq!(parts.len(), 5);
            assert_eq!(parts[0], "PHONEMIRROR_REQUEST_STREAM");
            let pc_name = parts[1];
            let nonce = parts[2];
            let session_token = parts[3];
            let sig = parts[4];
            let expected_sig = hmac_sha256_hex(
                pin.as_bytes(),
                format!("REQ|{}|{}|{}", pc_name, nonce, session_token).as_bytes(),
            );
            assert!(constant_time_eq(expected_sig.as_bytes(), sig.as_bytes()));

            let resp_sig = hmac_sha256_hex(
                pin.as_bytes(),
                format!("ACCEPT|{}|{}", nonce, session_token).as_bytes(),
            );
            let reply = format!("PHONEMIRROR_ACCEPT|{}|{}", nonce, resp_sig);
            server.send_to(reply.as_bytes(), src).expect("send accept");
        });

        let session =
            request_stream_authorization_with_pin_to(server_addr, pin, Duration::from_secs(2))
                .expect("valid pin should authorize");
        handle.join().unwrap();

        assert_eq!(session.target_ip, "127.0.0.1");
        assert_eq!(session.pin, pin);
        assert_eq!(session.session_token.len(), 32);
    }

    #[test]
    fn udp_auth_loopback_wrong_pin_fails_fast() {
        let server = UdpSocket::bind("127.0.0.1:0").expect("bind server");
        let server_addr = server.local_addr().unwrap();

        let handle = std::thread::spawn(move || {
            let mut buf = [0u8; 512];
            let (len, src) = server.recv_from(&mut buf).expect("recv req");
            let msg = std::str::from_utf8(&buf[..len]).unwrap();
            let parts: Vec<&str> = msg.split('|').collect();
            let nonce = parts[2];
            let reply = format!("PHONEMIRROR_AUTH_FAILED|{}", nonce);
            server
                .send_to(reply.as_bytes(), src)
                .expect("send auth failed");
        });

        let started = Instant::now();
        let err =
            request_stream_authorization_with_pin_to(server_addr, "000000", Duration::from_secs(5))
                .expect_err("wrong pin must return AuthFailed");
        handle.join().unwrap();

        assert!(matches!(err, AdbError::AuthFailed));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn udp_auth_loopback_rejects_with_valid_hmac() {
        let server = UdpSocket::bind("127.0.0.1:0").expect("bind server");
        let server_addr = server.local_addr().unwrap();
        let pin = "654321";

        let handle = std::thread::spawn(move || {
            let mut buf = [0u8; 512];
            let (len, src) = server.recv_from(&mut buf).expect("recv req");
            let msg = std::str::from_utf8(&buf[..len]).unwrap();
            let parts: Vec<&str> = msg.split('|').collect();
            let nonce = parts[2];
            let session_token = parts[3];
            let resp_sig = hmac_sha256_hex(
                pin.as_bytes(),
                format!("REJECT|{}|{}", nonce, session_token).as_bytes(),
            );
            let reply = format!("PHONEMIRROR_REJECT|{}|{}", nonce, resp_sig);
            server.send_to(reply.as_bytes(), src).expect("send reject");
        });

        let err =
            request_stream_authorization_with_pin_to(server_addr, pin, Duration::from_secs(2))
                .expect_err("signed reject must return StreamRejected");
        handle.join().unwrap();

        assert!(matches!(err, AdbError::StreamRejected));
    }

    #[test]
    fn udp_auth_ignores_spoofed_accept_and_times_out() {
        let server = UdpSocket::bind("127.0.0.1:0").expect("bind server");
        let server_addr = server.local_addr().unwrap();
        let pin = "112233";

        let handle = std::thread::spawn(move || {
            let mut buf = [0u8; 512];
            let (len, src) = server.recv_from(&mut buf).expect("recv req");
            let msg = std::str::from_utf8(&buf[..len]).unwrap();
            let parts: Vec<&str> = msg.split('|').collect();
            let nonce = parts[2];
            let session_token = parts[3];

            // 1. Spoofed ACCEPT with wrong HMAC
            let bad_hmac = format!("PHONEMIRROR_ACCEPT|{}|{}", nonce, "0".repeat(64));
            let _ = server.send_to(bad_hmac.as_bytes(), src);

            // 2. Spoofed ACCEPT with wrong nonce (even if signed with wrong nonce)
            let wrong_nonce = "ffffffffffffffffffffffffffffffff";
            let bad_nonce_sig = hmac_sha256_hex(
                pin.as_bytes(),
                format!("ACCEPT|{}|{}", wrong_nonce, session_token).as_bytes(),
            );
            let bad_nonce_pkt = format!("PHONEMIRROR_ACCEPT|{}|{}", wrong_nonce, bad_nonce_sig);
            let _ = server.send_to(bad_nonce_pkt.as_bytes(), src);
        });

        let err =
            request_stream_authorization_with_pin_to(server_addr, pin, Duration::from_millis(300))
                .expect_err("spoofed accept must be ignored and time out");
        handle.join().unwrap();
        assert!(matches!(err, AdbError::Timeout));

        // Also verify validate_stream_auth_reply rejects packets from another source IP
        let valid_sig = hmac_sha256_hex(pin.as_bytes(), b"ACCEPT|nonce1|tok1");
        let pkt = format!("PHONEMIRROR_ACCEPT|nonce1|{}", valid_sig);
        let expected_ip: IpAddr = "192.168.1.50".parse().unwrap();
        let attacker_ip: IpAddr = "192.168.1.99".parse().unwrap();
        assert!(
            validate_stream_auth_reply(&pkt, attacker_ip, expected_ip, pin, "nonce1", "tok1")
                .is_none()
        );
        assert!(matches!(
            validate_stream_auth_reply(&pkt, expected_ip, expected_ip, pin, "nonce1", "tok1"),
            Some(Ok(true))
        ));
    }

    #[test]
    fn udp_verify_phone_stop_packet_blocks_spoofing() {
        let session = StreamAuthSession {
            target_ip: "192.168.1.50".to_string(),
            pin: "482910".to_string(),
            session_token: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string(),
        };
        let target_ip: IpAddr = "192.168.1.50".parse().unwrap();
        let attacker_ip: IpAddr = "192.168.1.200".parse().unwrap();
        let nonce = "1234567890abcdef1234567890abcdef";
        let sig = hmac_sha256_hex(
            session.pin.as_bytes(),
            format!("STOP|{}|{}", session.session_token, nonce).as_bytes(),
        );
        let valid_pkt = format!("PHONEMIRROR_STOP|Pixel|192.168.1.50|{}|{}", nonce, sig);

        assert!(verify_phone_stop_packet(&valid_pkt, target_ip, &session));
        assert!(!verify_phone_stop_packet(&valid_pkt, attacker_ip, &session));

        let bad_sig_pkt = format!(
            "PHONEMIRROR_STOP|Pixel|192.168.1.50|{}|{}",
            nonce,
            "f".repeat(64)
        );
        assert!(!verify_phone_stop_packet(&bad_sig_pkt, target_ip, &session));
        assert!(!verify_phone_stop_packet(
            "PHONEMIRROR_STOP|Pixel|192.168.1.50",
            target_ip,
            &session
        ));

        let other_session = StreamAuthSession {
            target_ip: "192.168.1.50".to_string(),
            pin: "482910".to_string(),
            session_token: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_string(),
        };
        assert!(!verify_phone_stop_packet(
            &valid_pkt,
            target_ip,
            &other_session
        ));
    }

    #[test]
    fn udp_keepalive_ping_and_pc_stop_loopback() {
        let server = UdpSocket::bind("127.0.0.1:0").expect("bind server");
        let server_addr = server.local_addr().unwrap();
        let session = StreamAuthSession {
            target_ip: "127.0.0.1".to_string(),
            pin: "482910".to_string(),
            session_token: "0123456789abcdef0123456789abcdef".to_string(),
        };
        let session_srv = session.clone();

        let handle = std::thread::spawn(move || {
            let mut buf = [0u8; 512];

            // 1. PING -> reply spoofed STOP first, then valid OK
            let (len, src) = server.recv_from(&mut buf).expect("recv ping 1");
            let msg1 = std::str::from_utf8(&buf[..len]).unwrap();
            let p1: Vec<&str> = msg1.split('|').collect();
            assert_eq!(p1[0], "PHONEMIRROR_PING");
            assert_eq!(p1[1], session_srv.session_token);
            let nonce1 = p1[2];
            let expected_ping1 = hmac_sha256_hex(
                session_srv.pin.as_bytes(),
                format!("PING|{}|{}", session_srv.session_token, nonce1).as_bytes(),
            );
            assert!(constant_time_eq(
                expected_ping1.as_bytes(),
                p1[3].as_bytes()
            ));

            let spoof = format!("PHONEMIRROR_STOP|{}|{}", nonce1, "0".repeat(64));
            let _ = server.send_to(spoof.as_bytes(), src);
            let ok_sig = hmac_sha256_hex(
                session_srv.pin.as_bytes(),
                format!("OK|{}|{}", session_srv.session_token, nonce1).as_bytes(),
            );
            let ok_pkt = format!("PHONEMIRROR_OK|{}|{}", nonce1, ok_sig);
            server.send_to(ok_pkt.as_bytes(), src).expect("send ok");

            // 2. PING -> reply valid STOP
            let (len, src) = server.recv_from(&mut buf).expect("recv ping 2");
            let msg2 = std::str::from_utf8(&buf[..len]).unwrap();
            let p2: Vec<&str> = msg2.split('|').collect();
            assert_eq!(p2[0], "PHONEMIRROR_PING");
            let nonce2 = p2[2];
            let stop_sig = hmac_sha256_hex(
                session_srv.pin.as_bytes(),
                format!("STOP|{}|{}", session_srv.session_token, nonce2).as_bytes(),
            );
            let stop_pkt = format!("PHONEMIRROR_STOP|{}|{}", nonce2, stop_sig);
            server.send_to(stop_pkt.as_bytes(), src).expect("send stop");

            // 3. PC_STOP -> verify valid HMAC
            let (len, _) = server.recv_from(&mut buf).expect("recv pc_stop");
            let msg3 = std::str::from_utf8(&buf[..len]).unwrap();
            let p3: Vec<&str> = msg3.split('|').collect();
            assert_eq!(p3.len(), 4);
            assert_eq!(p3[0], "PHONEMIRROR_PC_STOP");
            assert_eq!(p3[1], session_srv.session_token);
            let expected_pc_stop = hmac_sha256_hex(
                session_srv.pin.as_bytes(),
                format!("PC_STOP|{}|{}", session_srv.session_token, p3[2]).as_bytes(),
            );
            assert!(constant_time_eq(
                expected_pc_stop.as_bytes(),
                p3[3].as_bytes()
            ));
        });

        assert!(!check_phone_stopped_auth_to(
            server_addr,
            &session,
            Duration::from_millis(500)
        ));
        assert!(check_phone_stopped_auth_to(
            server_addr,
            &session,
            Duration::from_millis(500)
        ));
        notify_pc_stopped_auth_to(server_addr, &session);

        handle.join().unwrap();
    }

    #[test]
    fn parse_companion_packet_sanitizes_name_and_validates_fields() {
        let fallback = Ipv4Addr::new(192, 168, 1, 77);
        let dev = parse_companion_packet("PHONEMIRROR_HERE|Pixel\r\n7|0.0.0.0|0", fallback)
            .expect("should parse");
        assert_eq!(dev.serial, "192.168.1.77:5555");
        assert_eq!(dev.model.as_deref(), Some("Pixel7"));
        assert!(dev.is_wireless);

        let dev2 = parse_companion_packet("PHONEMIRROR_HERE|Galaxy|192.168.0.20|5557", fallback)
            .expect("should parse explicit ip/port");
        assert_eq!(dev2.serial, "192.168.0.20:5557");
        assert_eq!(dev2.model.as_deref(), Some("Galaxy"));

        assert!(parse_companion_packet("INVALID|foo|1.2.3.4|5555", fallback).is_none());
    }

    #[test]
    fn request_stream_authorization_with_pin_rejects_invalid_pin_and_ip() {
        assert!(matches!(
            request_stream_authorization_with_pin("not-an-ip", "482910"),
            Err(AdbError::InvalidInput(_))
        ));
        assert!(matches!(
            request_stream_authorization_with_pin("127.0.0.1", "12345"),
            Err(AdbError::InvalidInput(_))
        ));
        assert!(matches!(
            request_stream_authorization_with_pin("127.0.0.1", "12ab56"),
            Err(AdbError::InvalidInput(_))
        ));
    }
}
