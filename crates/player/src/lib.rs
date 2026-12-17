//! Crate `phone_mirror_player`
//!
//! Lógica pura de resolução de binários (`scrcpy`), validação de entradas de rede/PIN,
//! construção de argumentos do `scrcpy`, máquina de estados de reconexão automática,
//! diagnósticos de inicialização e resiliência a mutexes envenenados.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use phone_mirror_adb::{
    resolve_adb_path, verify_phone_stop_packet, AdbClient, AdbDevice, AdbError, StreamAuthSession,
};

pub const SCRCPY_NOT_FOUND_MSG: &str = "Componente de vídeo (scrcpy) não encontrado. Reinstale o PhoneMirror ou coloque scrcpy.exe na pasta 'scrcpy' ao lado do executável (ou defina SCRCPY_PATH).";
pub const DEFAULT_MAX_RECONNECT_ATTEMPTS: u32 = 5;

fn scrcpy_candidate_names() -> &'static [&'static str] {
    if cfg!(windows) {
        &["scrcpy.exe"]
    } else {
        &["scrcpy", "scrcpy.exe"]
    }
}

fn find_scrcpy_in_dir(dir: &Path) -> Option<PathBuf> {
    for name in scrcpy_candidate_names() {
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

/// Resolve o caminho do binário `scrcpy` de forma determinística e sem fallback cego.
/// Ordem: `SCRCPY_PATH` -> `<exe_dir>` & `<exe_dir>\scrcpy` -> WinGet `Genymobile.scrcpy*` -> `PATH`.
pub fn resolve_scrcpy_path_with(
    exe_dir: Option<&Path>,
    env_scrcpy: Option<&Path>,
    winget_root: Option<&Path>,
    path_dirs: &[PathBuf],
) -> Result<PathBuf, String> {
    // 1. Variável de ambiente SCRCPY_PATH
    if let Some(p) = env_scrcpy {
        if !p.as_os_str().is_empty() && p.is_file() {
            return Ok(p.to_path_buf());
        }
    }

    // 2. Diretório do executável (<exe_dir>\scrcpy.exe e <exe_dir>\scrcpy\scrcpy.exe)
    if let Some(dir) = exe_dir {
        if let Some(found) = find_scrcpy_in_dir(dir) {
            return Ok(found);
        }
        if let Some(found) = find_scrcpy_in_dir(&dir.join("scrcpy")) {
            return Ok(found);
        }
    }

    // 3. Pacotes WinGet Genymobile.scrcpy* (varredura determinística de 1 nível)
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
            if let Some(found) = find_scrcpy_in_dir(&pkg) {
                return Ok(found);
            }
            for sub in sorted_subdirs(&pkg) {
                if let Some(found) = find_scrcpy_in_dir(&sub) {
                    return Ok(found);
                }
            }
        }
    }

    // 4. Diretórios do PATH (verificando existência real como arquivo)
    for dir in path_dirs {
        if let Some(found) = find_scrcpy_in_dir(dir) {
            return Ok(found);
        }
    }

    Err(SCRCPY_NOT_FOUND_MSG.to_string())
}

pub fn resolve_scrcpy_path() -> Result<PathBuf, String> {
    let env_scrcpy = std::env::var_os("SCRCPY_PATH")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));

    let winget_root = std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(|l| {
            PathBuf::from(l)
                .join("Microsoft")
                .join("WinGet")
                .join("Packages")
        });

    let path_dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();

    resolve_scrcpy_path_with(
        exe_dir.as_deref(),
        env_scrcpy.as_deref(),
        winget_root.as_deref(),
        &path_dirs,
    )
}

pub fn format_adb_missing_error(err: &AdbError) -> String {
    match err {
        AdbError::NotFound => {
            "Componente ADB (adb.exe) não encontrado. Reinstale o PhoneMirror ou coloque adb.exe na pasta 'scrcpy' ao lado do executável (ou defina ADB_PATH).".to_string()
        }
        other => other.to_string(),
    }
}

#[derive(Debug, Clone)]
pub struct StartupDiagnostics {
    pub adb: Option<AdbClient>,
    pub adb_error: Option<String>,
    pub scrcpy_path: Option<PathBuf>,
    pub scrcpy_error: Option<String>,
}

impl StartupDiagnostics {
    pub fn from_results(
        adb_res: Result<AdbClient, AdbError>,
        scrcpy_res: Result<PathBuf, String>,
    ) -> Self {
        let (adb, adb_error) = match adb_res {
            Ok(client) => (Some(client), None),
            Err(err) => (None, Some(format_adb_missing_error(&err))),
        };
        let (scrcpy_path, scrcpy_error) = match scrcpy_res {
            Ok(path) => (Some(path), None),
            Err(err) => (None, Some(err)),
        };
        Self {
            adb,
            adb_error,
            scrcpy_path,
            scrcpy_error,
        }
    }

    pub fn detect() -> Self {
        // Garante que `resolve_adb_path` falhe sem pânico se o ADB não estiver presente.
        let adb_res = match resolve_adb_path() {
            Ok(path) => Ok(AdbClient::from_path(path)),
            Err(err) => Err(err),
        };
        Self::from_results(adb_res, resolve_scrcpy_path())
    }

    pub fn can_mirror(&self) -> bool {
        self.adb.is_some() && self.scrcpy_path.is_some()
    }

    pub fn has_errors(&self) -> bool {
        self.adb_error.is_some() || self.scrcpy_error.is_some()
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Profile {
    Competitivo,
    Produtividade,
    Economia,
}

impl Profile {
    pub fn max_fps(self) -> u32 {
        match self {
            Self::Competitivo => 120,
            Self::Produtividade => 60,
            Self::Economia => 30,
        }
    }

    pub fn video_bit_rate(self) -> &'static str {
        match self {
            Self::Competitivo => "16M",
            Self::Produtividade => "8M",
            Self::Economia => "4M",
        }
    }

    pub fn max_size(self) -> u32 {
        match self {
            Self::Competitivo | Self::Produtividade => 1920,
            Self::Economia => 1280,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Competitivo => "Competitivo (120 FPS)",
            Self::Produtividade => "Produtividade (60 FPS)",
            Self::Economia => "Economia (30 FPS)",
        }
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum VideoCodec {
    H264,
    H265,
    Av1,
}

impl VideoCodec {
    pub fn as_scrcpy_flag(self) -> &'static str {
        match self {
            Self::H264 => "h264",
            Self::H265 => "h265",
            Self::Av1 => "av1",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::H264 => "H.264",
            Self::H265 => "H.265",
            Self::Av1 => "AV1",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScrcpyLaunchConfig {
    pub serial: String,
    pub profile: Profile,
    pub codec: VideoCodec,
    pub screen_off: bool,
    pub audio_enabled: bool,
    pub record_enabled: bool,
    pub record_path: Option<PathBuf>,
}

pub fn default_record_dir_with(user_profile: Option<&Path>, home: Option<&Path>) -> PathBuf {
    if let Some(up) = user_profile {
        if !up.as_os_str().is_empty() {
            return up.join("Videos").join("PhoneMirror");
        }
    }
    if let Some(h) = home {
        if !h.as_os_str().is_empty() {
            return h.join("Videos").join("PhoneMirror");
        }
    }
    PathBuf::from("PhoneMirror_Recordings")
}

pub fn default_record_dir() -> PathBuf {
    let user_profile = std::env::var_os("USERPROFILE")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let home = std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    default_record_dir_with(user_profile.as_deref(), home.as_deref())
}

pub fn default_record_path_in(dir: &Path, timestamp_secs: u64) -> PathBuf {
    dir.join(format!("PhoneMirror_{}.mp4", timestamp_secs))
}

pub fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn normalize_record_path(
    raw: Option<&Path>,
    fallback_dir: &Path,
    timestamp_secs: u64,
) -> PathBuf {
    let Some(path) = raw else {
        return default_record_path_in(fallback_dir, timestamp_secs);
    };
    let raw_str = path.to_string_lossy();
    let trimmed = raw_str.trim();
    if trimmed.is_empty() {
        return default_record_path_in(fallback_dir, timestamp_secs);
    }

    let trimmed_path = PathBuf::from(trimmed);
    if trimmed.ends_with('/') || trimmed.ends_with('\\') || trimmed_path.is_dir() {
        return default_record_path_in(&trimmed_path, timestamp_secs);
    }

    let has_mp4 = trimmed_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("mp4"));

    if has_mp4 {
        trimmed_path
    } else if trimmed_path.extension().is_none() {
        trimmed_path.with_extension("mp4")
    } else {
        PathBuf::from(format!("{}.mp4", trimmed))
    }
}

pub fn build_scrcpy_args_with_fallback(
    config: &ScrcpyLaunchConfig,
    fallback_dir: &Path,
    timestamp_secs: u64,
) -> Result<(Vec<String>, Option<PathBuf>), String> {
    let serial = config.serial.trim();
    if serial.is_empty() || serial.chars().any(char::is_whitespace) || serial.starts_with('-') {
        return Err("Serial de dispositivo inválido para iniciar o scrcpy.".to_string());
    }

    let mut args = vec![
        format!("--serial={}", serial),
        format!("--max-fps={}", config.profile.max_fps()),
        format!("--video-bit-rate={}", config.profile.video_bit_rate()),
        format!("--max-size={}", config.profile.max_size()),
        format!("--video-codec={}", config.codec.as_scrcpy_flag()),
        "--stay-awake".to_string(),
        "--window-title=PhoneMirror".to_string(),
        "--keyboard=uhid".to_string(),
        "--gamepad=uhid".to_string(),
    ];

    if config.screen_off {
        args.push("--turn-screen-off".to_string());
    }
    if !config.audio_enabled {
        args.push("--no-audio".to_string());
    }

    let resolved_record_path = if config.record_enabled {
        let final_path =
            normalize_record_path(config.record_path.as_deref(), fallback_dir, timestamp_secs);
        args.push(format!("--record={}", final_path.display()));
        Some(final_path)
    } else {
        None
    };

    Ok((args, resolved_record_path))
}

pub fn build_scrcpy_args(config: &ScrcpyLaunchConfig) -> Result<Vec<String>, String> {
    let (args, _) =
        build_scrcpy_args_with_fallback(config, &default_record_dir(), current_unix_secs())?;
    Ok(args)
}

/// Valida entrada `IP:Porta` (IPv4, hostname ou IPv6 entre colchetes).
pub fn parse_ip_port(input: &str) -> Result<(String, u16), String> {
    let addr = input.trim();
    if addr.is_empty() || addr.chars().any(char::is_whitespace) || addr.starts_with('-') {
        return Err("Informe um endereço IP:Porta válido (ex: 192.168.1.50:5555).".to_string());
    }

    let (host, port_str) = if let Some(rest) = addr.strip_prefix('[') {
        let Some((ipv6_str, port)) = rest.split_once("]:") else {
            return Err("Endereço IPv6:Porta inválido.".to_string());
        };
        if ipv6_str.parse::<Ipv6Addr>().is_err() {
            return Err("Endereço IPv6 inválido.".to_string());
        }
        (format!("[{}]", ipv6_str), port)
    } else {
        let Some((h, port)) = addr.rsplit_once(':') else {
            return Err("Informe o endereço no formato IP:PORTA.".to_string());
        };
        if h.is_empty() || h.contains(':') {
            return Err("Host inválido.".to_string());
        }
        let valid_host = h.parse::<Ipv4Addr>().is_ok()
            || (h
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
                && !h.starts_with('.')
                && !h.ends_with('.')
                && !h.starts_with('-'));
        if !valid_host {
            return Err("Host inválido.".to_string());
        }
        (h.to_string(), port)
    };

    if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Porta inválida.".to_string());
    }
    let port: u16 = port_str
        .parse()
        .map_err(|_| "Porta inválida (use 1 a 65535).".to_string())?;
    if port == 0 {
        return Err("A porta deve estar entre 1 e 65535.".to_string());
    }

    Ok((host, port))
}

pub fn is_valid_companion_pin(pin: &str) -> bool {
    let trimmed = pin.trim();
    trimmed.len() == 6 && trimmed.bytes().all(|b| b.is_ascii_digit())
}

pub fn should_accept_stop_packet(
    packet: &str,
    src_ip: IpAddr,
    session: Option<&StreamAuthSession>,
) -> bool {
    match session {
        Some(active) => verify_phone_stop_packet(packet, src_ip, active),
        None => false,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReconnectTarget {
    Usb {
        serial: String,
    },
    Wifi {
        serial: String,
        ip: String,
        port: u16,
    },
}

impl ReconnectTarget {
    pub fn serial(&self) -> &str {
        match self {
            Self::Usb { serial } | Self::Wifi { serial, .. } => serial,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReconnectFailureOutcome {
    Ignored,
    ScheduledRetry {
        next_attempt: u32,
        max_attempts: u32,
        delay: Duration,
    },
    Exhausted {
        max_attempts: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutoReconnectState {
    Idle,
    WaitingBackoff {
        target: ReconnectTarget,
        attempt: u32,
        max_attempts: u32,
        next_retry_at: Instant,
        generation: u64,
    },
    Attempting {
        target: ReconnectTarget,
        attempt: u32,
        max_attempts: u32,
        generation: u64,
    },
}

pub fn backoff_for_attempt(attempt: u32) -> Duration {
    Duration::from_secs(1u64 << attempt.saturating_sub(1).min(4))
}

pub fn should_trigger_reconnect(
    auto_reconnect_enabled: bool,
    exit_success: bool,
    user_stopped: bool,
    phone_stopped: bool,
) -> bool {
    auto_reconnect_enabled && !exit_success && !user_stopped && !phone_stopped
}

impl AutoReconnectState {
    pub fn is_idle(&self) -> bool {
        matches!(self, Self::Idle)
    }

    pub fn on_unexpected_exit(
        &mut self,
        now: Instant,
        enabled: bool,
        target: ReconnectTarget,
        generation: u64,
    ) -> bool {
        if !enabled {
            *self = Self::Idle;
            return false;
        }
        let delay = backoff_for_attempt(1);
        *self = Self::WaitingBackoff {
            target,
            attempt: 1,
            max_attempts: DEFAULT_MAX_RECONNECT_ATTEMPTS,
            next_retry_at: now + delay,
            generation,
        };
        true
    }

    pub fn poll_due(&mut self, now: Instant) -> Option<(ReconnectTarget, u32, u32, u64)> {
        let Self::WaitingBackoff {
            target,
            attempt,
            max_attempts,
            next_retry_at,
            generation,
        } = self
        else {
            return None;
        };
        if now < *next_retry_at {
            return None;
        }
        let target_cloned = target.clone();
        let att = *attempt;
        let max_att = *max_attempts;
        let gen_id = *generation;
        *self = Self::Attempting {
            target: target_cloned.clone(),
            attempt: att,
            max_attempts: max_att,
            generation: gen_id,
        };
        Some((target_cloned, att, max_att, gen_id))
    }

    pub fn on_attempt_succeeded(&mut self, generation: u64) -> bool {
        if let Self::Attempting { generation: g, .. } = self {
            if *g == generation {
                *self = Self::Idle;
                return true;
            }
        }
        false
    }

    pub fn on_attempt_failed(&mut self, now: Instant, generation: u64) -> ReconnectFailureOutcome {
        let Self::Attempting {
            target,
            attempt,
            max_attempts,
            generation: g,
        } = self
        else {
            return ReconnectFailureOutcome::Ignored;
        };

        if *g != generation {
            return ReconnectFailureOutcome::Ignored;
        }

        if *attempt >= *max_attempts {
            let max_att = *max_attempts;
            *self = Self::Idle;
            return ReconnectFailureOutcome::Exhausted {
                max_attempts: max_att,
            };
        }

        let next_attempt = *attempt + 1;
        let max_att = *max_attempts;
        let delay = backoff_for_attempt(next_attempt);
        let target_cloned = target.clone();
        *self = Self::WaitingBackoff {
            target: target_cloned,
            attempt: next_attempt,
            max_attempts: max_att,
            next_retry_at: now + delay,
            generation,
        };
        ReconnectFailureOutcome::ScheduledRetry {
            next_attempt,
            max_attempts: max_att,
            delay,
        }
    }

    pub fn cancel(&mut self) {
        *self = Self::Idle;
    }

    pub fn status_text(&self, now: Instant) -> Option<String> {
        match self {
            Self::Idle => None,
            Self::WaitingBackoff {
                attempt,
                max_attempts,
                next_retry_at,
                ..
            } => {
                let secs = next_retry_at
                    .saturating_duration_since(now)
                    .as_secs_f32()
                    .ceil()
                    .max(1.0) as u64;
                Some(format!(
                    "Reconectando ({}/{}) em {}s...",
                    attempt, max_attempts, secs
                ))
            }
            Self::Attempting {
                attempt,
                max_attempts,
                ..
            } => Some(format!("Reconectando ({}/{})...", attempt, max_attempts)),
        }
    }
}

/// Adquire o lock de um `Mutex` recuperando automaticamente em caso de envenenamento.
pub fn lock_resilient<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn clear_log(log: &Mutex<Vec<String>>) {
    lock_resilient(log).clear();
}

pub fn push_log_line(log: &Mutex<Vec<String>>, line: String) {
    lock_resilient(log).push(line);
}

pub fn snapshot_log(log: &Mutex<Vec<String>>) -> Vec<String> {
    lock_resilient(log).clone()
}

/// Remove duplicatas do mesmo aparelho (Depuração Wi-Fi gera serial mDNS + IP).
pub fn dedupe_devices(list: Vec<AdbDevice>) -> Vec<AdbDevice> {
    let mut out: Vec<AdbDevice> = Vec::new();
    for d in list {
        let key = d.model.clone().unwrap_or_else(|| d.serial.clone());
        if let Some(existing) = out
            .iter_mut()
            .find(|e| e.model.clone().unwrap_or_else(|| e.serial.clone()) == key)
        {
            // Prefere o serial IP:porta, que funciona em qualquer rede.
            if d.serial.contains(':') && (!existing.serial.contains(':') || d.state == "device") {
                *existing = d;
            }
        } else {
            out.push(d);
        }
    }
    out
}

pub fn friendly_error(log: &[String]) -> String {
    let all = log.join("\n");
    if all.contains("unauthorized") {
        "Autorize a depuração na tela do celular e tente de novo.".into()
    } else if all.contains("Could not connect")
        || all.contains("Could not find any ADB device")
        || all.contains("not found")
    {
        "Celular não encontrado. Confira se ele está no mesmo Wi-Fi e com a Depuração ligada."
            .into()
    } else if all.contains("Audio") && (all.contains("API") || all.contains("Android 11")) {
        "Áudio não suportado neste aparelho (requer Android 11+). Desmarque a opção de Áudio e tente novamente.".into()
    } else if all.contains("encoder")
        && (all.contains("av1") || all.contains("h265") || all.contains("hevc"))
    {
        "Codec de vídeo não suportado pelo aparelho. Troque o codec para H.264 e tente novamente."
            .into()
    } else if let Some(e) = log.iter().rev().find(|l| l.contains("ERROR")) {
        e.replace("ERROR: ", "Erro: ")
    } else {
        "A conexão com o celular foi interrompida.".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use phone_mirror_adb::hmac_sha256_hex;
    use std::fs::{self, File};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    fn make_temp_dir(prefix: &str) -> PathBuf {
        let id = TEMP_SEQ.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "pm_player_test_{}_{}_{}",
            prefix,
            std::process::id(),
            id
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    fn scrcpy_bin_name() -> &'static str {
        if cfg!(windows) {
            "scrcpy.exe"
        } else {
            "scrcpy"
        }
    }

    #[test]
    fn resolve_scrcpy_path_priority_and_is_file_checks() {
        let root = make_temp_dir("resolve_scrcpy");
        let env_file = root.join("custom").join(scrcpy_bin_name());
        let exe_dir = root.join("app");
        let exe_direct = exe_dir.join(scrcpy_bin_name());
        let exe_subdir = exe_dir.join("scrcpy").join(scrcpy_bin_name());
        let winget_root = root.join("winget");
        let winget_bin = winget_root
            .join("Genymobile.scrcpy_v3.1")
            .join("scrcpy-win64-v3.1")
            .join(scrcpy_bin_name());
        let path_dir = root.join("path_bin");
        let path_bin = path_dir.join(scrcpy_bin_name());

        for f in [&env_file, &exe_direct, &exe_subdir, &winget_bin, &path_bin] {
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            File::create(f).unwrap();
        }

        // 1. SCRCPY_PATH vence tudo
        let got = resolve_scrcpy_path_with(
            Some(&exe_dir),
            Some(&env_file),
            Some(&winget_root),
            std::slice::from_ref(&path_dir),
        )
        .unwrap();
        assert_eq!(got, env_file);

        // 2. Diretório chamado scrcpy.exe em SCRCPY_PATH não deve casar (armadilha .is_file())
        let fake_dir_env = root.join("fake_env_dir.exe");
        fs::create_dir_all(&fake_dir_env).unwrap();
        let got = resolve_scrcpy_path_with(
            Some(&exe_dir),
            Some(&fake_dir_env),
            Some(&winget_root),
            std::slice::from_ref(&path_dir),
        )
        .unwrap();
        assert_eq!(got, exe_direct);

        // 3. <exe_dir>\scrcpy\<bin> quando <exe_dir>\<bin> não é arquivo
        fs::remove_file(&exe_direct).unwrap();
        fs::create_dir_all(&exe_direct).unwrap(); // outro dir-as-file trap
        let got = resolve_scrcpy_path_with(
            Some(&exe_dir),
            None,
            Some(&winget_root),
            std::slice::from_ref(&path_dir),
        )
        .unwrap();
        assert_eq!(got, exe_subdir);

        // 4. WinGet Genymobile.scrcpy* vence PATH
        fs::remove_file(&exe_subdir).unwrap();
        let got = resolve_scrcpy_path_with(
            Some(&exe_dir),
            None,
            Some(&winget_root),
            std::slice::from_ref(&path_dir),
        )
        .unwrap();
        assert_eq!(got, winget_bin);

        // 5. Fallback para PATH
        fs::remove_file(&winget_bin).unwrap();
        let got = resolve_scrcpy_path_with(
            Some(&exe_dir),
            None,
            Some(&winget_root),
            std::slice::from_ref(&path_dir),
        )
        .unwrap();
        assert_eq!(got, path_bin);

        // 6. Ausente em todos os lugares retorna Err sem mencionar winget
        fs::remove_file(&path_bin).unwrap();
        let err = resolve_scrcpy_path_with(
            Some(&exe_dir),
            None,
            Some(&winget_root),
            std::slice::from_ref(&path_dir),
        )
        .unwrap_err();
        assert!(!err.to_lowercase().contains("winget"));
        assert!(err.contains("scrcpy.exe"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn startup_diagnostics_are_non_panicking_and_actionable() {
        let fake_adb = AdbClient::from_path(PathBuf::from("C:\\fake\\adb.exe"));
        let fake_scrcpy = PathBuf::from("C:\\fake\\scrcpy.exe");

        let only_scrcpy =
            StartupDiagnostics::from_results(Err(AdbError::NotFound), Ok(fake_scrcpy.clone()));
        assert!(!only_scrcpy.can_mirror());
        assert!(only_scrcpy.has_errors());
        assert!(only_scrcpy.adb.is_none());
        assert!(only_scrcpy
            .adb_error
            .as_deref()
            .unwrap()
            .contains("adb.exe"));
        assert_eq!(
            only_scrcpy.scrcpy_path.as_deref(),
            Some(fake_scrcpy.as_path())
        );
        assert!(only_scrcpy.scrcpy_error.is_none());

        let only_adb = StartupDiagnostics::from_results(
            Ok(fake_adb.clone()),
            Err(SCRCPY_NOT_FOUND_MSG.to_string()),
        );
        assert!(!only_adb.can_mirror());
        assert!(only_adb.has_errors());
        assert!(only_adb.adb.is_some());
        assert!(only_adb.adb_error.is_none());
        let scrcpy_err = only_adb.scrcpy_error.as_deref().unwrap();
        assert!(!scrcpy_err.to_lowercase().contains("winget"));

        let both_missing = StartupDiagnostics::from_results(
            Err(AdbError::NotFound),
            Err(SCRCPY_NOT_FOUND_MSG.to_string()),
        );
        assert!(!both_missing.can_mirror());
        assert!(both_missing.adb_error.is_some());
        assert!(both_missing.scrcpy_error.is_some());

        let ready = StartupDiagnostics::from_results(Ok(fake_adb), Ok(fake_scrcpy));
        assert!(ready.can_mirror());
        assert!(!ready.has_errors());
    }

    #[test]
    fn build_scrcpy_args_covers_profiles_codecs_audio_and_recording() {
        let fallback_dir = PathBuf::from("C:\\Users\\Test\\Videos\\PhoneMirror");

        // 1. Competitivo + H264 + audio on + no record
        let cfg_comp = ScrcpyLaunchConfig {
            serial: "192.168.1.50:5555".into(),
            profile: Profile::Competitivo,
            codec: VideoCodec::H264,
            screen_off: false,
            audio_enabled: true,
            record_enabled: false,
            record_path: None,
        };
        let (args, rec) =
            build_scrcpy_args_with_fallback(&cfg_comp, &fallback_dir, 1700000000).unwrap();
        assert!(rec.is_none());
        assert!(args.contains(&"--serial=192.168.1.50:5555".to_string()));
        assert!(args.contains(&"--max-fps=120".to_string()));
        assert!(args.contains(&"--video-bit-rate=16M".to_string()));
        assert!(args.contains(&"--max-size=1920".to_string()));
        assert!(args.contains(&"--video-codec=h264".to_string()));
        assert!(args.contains(&"--stay-awake".to_string()));
        assert!(args.contains(&"--window-title=PhoneMirror".to_string()));
        assert!(args.contains(&"--keyboard=uhid".to_string()));
        assert!(args.contains(&"--gamepad=uhid".to_string()));
        assert!(!args.contains(&"--no-audio".to_string()));
        assert!(!args.contains(&"--turn-screen-off".to_string()));

        // 2. Produtividade + H265 + audio off + screen off + default record path
        let cfg_prod = ScrcpyLaunchConfig {
            serial: "ABC12345".into(),
            profile: Profile::Produtividade,
            codec: VideoCodec::H265,
            screen_off: true,
            audio_enabled: false,
            record_enabled: true,
            record_path: None,
        };
        let (args, rec) = build_scrcpy_args_with_fallback(&cfg_prod, &fallback_dir, 12345).unwrap();
        assert!(args.contains(&"--max-fps=60".to_string()));
        assert!(args.contains(&"--video-bit-rate=8M".to_string()));
        assert!(args.contains(&"--max-size=1920".to_string()));
        assert!(args.contains(&"--video-codec=h265".to_string()));
        assert!(args.contains(&"--turn-screen-off".to_string()));
        assert!(args.contains(&"--no-audio".to_string()));
        let expected_default = fallback_dir.join("PhoneMirror_12345.mp4");
        assert_eq!(rec.as_ref(), Some(&expected_default));
        assert!(args.contains(&format!("--record={}", expected_default.display())));

        // 3. Economia + AV1 + custom record path without .mp4 extension
        let cfg_eco = ScrcpyLaunchConfig {
            serial: "10.0.0.5:39815".into(),
            profile: Profile::Economia,
            codec: VideoCodec::Av1,
            screen_off: false,
            audio_enabled: true,
            record_enabled: true,
            record_path: Some(PathBuf::from("C:\\Captures\\gameplay")),
        };
        let (args, rec) = build_scrcpy_args_with_fallback(&cfg_eco, &fallback_dir, 999).unwrap();
        assert!(args.contains(&"--max-fps=30".to_string()));
        assert!(args.contains(&"--video-bit-rate=4M".to_string()));
        assert!(args.contains(&"--max-size=1280".to_string()));
        assert!(args.contains(&"--video-codec=av1".to_string()));
        assert_eq!(rec, Some(PathBuf::from("C:\\Captures\\gameplay.mp4")));
        assert!(args.contains(&"--record=C:\\Captures\\gameplay.mp4".to_string()));

        // 4. Serial inválido rejeitado
        let cfg_bad = ScrcpyLaunchConfig {
            serial: "-s bad".into(),
            ..cfg_comp
        };
        assert!(build_scrcpy_args(&cfg_bad).is_err());
    }

    #[test]
    fn poisoned_mutex_recovers_without_panicking() {
        let log = Arc::new(Mutex::new(vec!["linha inicial".to_string()]));
        let log_clone = Arc::clone(&log);

        let handle = std::thread::spawn(move || {
            let mut guard = log_clone.lock().unwrap();
            guard.push("antes do panic".to_string());
            panic!("falha simulada na thread de stderr");
        });
        assert!(handle.join().is_err());
        assert!(log.is_poisoned());

        push_log_line(&log, "apos recuperacao".to_string());
        let snap = snapshot_log(&log);
        assert_eq!(
            snap,
            vec!["linha inicial", "antes do panic", "apos recuperacao"]
        );
        clear_log(&log);
        assert!(snapshot_log(&log).is_empty());

        let auth_mutex = Arc::new(Mutex::new(Some(StreamAuthSession {
            target_ip: "192.168.1.50".into(),
            pin: "123456".into(),
            session_token: "token_abc".into(),
        })));
        let auth_clone = Arc::clone(&auth_mutex);
        let h2 = std::thread::spawn(move || {
            let _g = auth_clone.lock().unwrap();
            panic!("poison auth mutex");
        });
        assert!(h2.join().is_err());
        let recovered = lock_resilient(&auth_mutex).take();
        assert!(recovered.is_some());
        assert!(lock_resilient(&auth_mutex).is_none());
    }

    #[test]
    fn auto_reconnect_state_machine_and_exit_policy() {
        assert!(!should_trigger_reconnect(false, false, false, false));
        assert!(!should_trigger_reconnect(true, true, false, false)); // saída normal (status.success)
        assert!(!should_trigger_reconnect(true, false, true, false)); // Stop do usuário
        assert!(!should_trigger_reconnect(true, false, false, true)); // Stop pelo celular
        assert!(should_trigger_reconnect(true, false, false, false)); // queda inesperada

        let t0 = Instant::now();
        let target = ReconnectTarget::Wifi {
            serial: "192.168.1.50:5555".into(),
            ip: "192.168.1.50".into(),
            port: 5555,
        };
        let mut state = AutoReconnectState::Idle;

        assert!(!state.on_unexpected_exit(t0, false, target.clone(), 1));
        assert!(state.is_idle());

        assert!(state.on_unexpected_exit(t0, true, target.clone(), 1));
        assert!(state.poll_due(t0 + Duration::from_millis(999)).is_none());

        let expected_delays = [1u64, 2, 4, 8, 16];
        let mut cursor = t0;
        for (idx, secs) in expected_delays.iter().enumerate() {
            let attempt_num = (idx + 1) as u32;
            cursor += Duration::from_secs(*secs);
            let due = state.poll_due(cursor).expect("retry should become due");
            assert_eq!(due.1, attempt_num);
            assert_eq!(due.2, 5);
            assert_eq!(due.3, 1);
            assert!(state.status_text(cursor).is_some());

            // Geração obsoleta deve ser ignorada
            assert_eq!(
                state.on_attempt_failed(cursor, 999),
                ReconnectFailureOutcome::Ignored
            );

            let outcome = state.on_attempt_failed(cursor, 1);
            if attempt_num < 5 {
                let next_delay = Duration::from_secs(expected_delays[idx + 1]);
                assert_eq!(
                    outcome,
                    ReconnectFailureOutcome::ScheduledRetry {
                        next_attempt: attempt_num + 1,
                        max_attempts: 5,
                        delay: next_delay,
                    }
                );
            } else {
                assert_eq!(
                    outcome,
                    ReconnectFailureOutcome::Exhausted { max_attempts: 5 }
                );
                assert!(state.is_idle());
            }
        }

        // Sucesso e cancelamento
        assert!(state.on_unexpected_exit(t0, true, target, 2));
        assert!(state.poll_due(t0 + Duration::from_secs(1)).is_some());
        assert!(!state.on_attempt_succeeded(1)); // geração errada ignorada
        assert!(state.on_attempt_succeeded(2));
        assert!(state.is_idle());

        assert!(state.on_unexpected_exit(
            t0,
            true,
            ReconnectTarget::Usb {
                serial: "USB123".into()
            },
            3
        ));
        state.cancel();
        assert!(state.is_idle());
        assert!(state.status_text(t0).is_none());
    }

    #[test]
    fn input_validation_and_stop_packet_verification() {
        assert_eq!(
            parse_ip_port(" 192.168.1.50:39815 ").unwrap(),
            ("192.168.1.50".to_string(), 39815)
        );
        assert_eq!(
            parse_ip_port("[::1]:5555").unwrap(),
            ("[::1]".to_string(), 5555)
        );
        assert_eq!(
            parse_ip_port("phone.local:5555").unwrap(),
            ("phone.local".to_string(), 5555)
        );

        assert!(parse_ip_port("").is_err());
        assert!(parse_ip_port("192.168.1.50").is_err());
        assert!(parse_ip_port("192.168.1.50:0").is_err());
        assert!(parse_ip_port("192.168.1.50:+5555").is_err());
        assert!(parse_ip_port("192.168.1.50:65536").is_err());
        assert!(parse_ip_port("192.168.1.50:5555 extra").is_err());
        assert!(parse_ip_port("-s 192.168.1.50:5555").is_err());

        assert!(is_valid_companion_pin(" 482910 "));
        assert!(!is_valid_companion_pin("48291"));
        assert!(!is_valid_companion_pin("48291a"));

        let session = StreamAuthSession {
            target_ip: "192.168.1.50".into(),
            pin: "482910".into(),
            session_token: "0123456789abcdef0123456789abcdef".into(),
        };
        let nonce = "fedcba9876543210fedcba9876543210";
        let sig = hmac_sha256_hex(
            session.pin.as_bytes(),
            format!("STOP|{}|{}", session.session_token, nonce).as_bytes(),
        );
        let valid_pkt = format!("PHONEMIRROR_STOP|Pixel|192.168.1.50|{}|{}", nonce, sig);

        let expected_ip: IpAddr = "192.168.1.50".parse().unwrap();
        let wrong_ip: IpAddr = "192.168.1.99".parse().unwrap();

        // Sem sessão ativa: rejeita
        assert!(!should_accept_stop_packet(&valid_pkt, expected_ip, None));
        // IP errado: rejeita
        assert!(!should_accept_stop_packet(
            &valid_pkt,
            wrong_ip,
            Some(&session)
        ));
        // HMAC adulterado: rejeita
        let bad_pkt = format!(
            "PHONEMIRROR_STOP|Pixel|192.168.1.50|{}|{}",
            nonce,
            "0".repeat(64)
        );
        assert!(!should_accept_stop_packet(
            &bad_pkt,
            expected_ip,
            Some(&session)
        ));
        // Pacote legado sem assinatura: rejeita
        assert!(!should_accept_stop_packet(
            "PHONEMIRROR_STOP|Pixel|192.168.1.50",
            expected_ip,
            Some(&session)
        ));
        // Válido: aceita
        assert!(should_accept_stop_packet(
            &valid_pkt,
            expected_ip,
            Some(&session)
        ));
    }
}
