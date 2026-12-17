#![windows_subsystem = "windows"]

use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::net::{SocketAddr, UdpSocket};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Color32, RichText, Stroke, Vec2};
use phone_mirror_adb::{
    check_phone_stopped_auth, notify_pc_stopped_auth, parse_companion_packet,
    request_stream_authorization_with_pin, AdbClient, AdbDevice, AdbError, StreamAuthSession,
    PC_NOTIFY_PORT,
};
use phone_mirror_player::{
    build_scrcpy_args_with_fallback, clear_log, current_unix_secs, dedupe_devices,
    default_record_dir, format_adb_missing_error, friendly_error, is_valid_companion_pin,
    lock_resilient, parse_ip_port, push_log_line, resolve_scrcpy_path, should_accept_stop_packet,
    should_trigger_reconnect, snapshot_log, AutoReconnectState, Profile, ReconnectFailureOutcome,
    ReconnectTarget, ScrcpyLaunchConfig, StartupDiagnostics, VideoCodec, SCRCPY_NOT_FOUND_MSG,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem},
    MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};

const NO_WINDOW: u32 = 0x0800_0000;

#[derive(PartialEq, Clone, Copy)]
enum Mode {
    Wifi,
    Usb,
}

enum Msg {
    Devices(Vec<AdbDevice>),
    CompanionFound(AdbDevice),
    PhoneStoppedStream,
    Paired {
        msg: String,
        suggested_ip: String,
    },
    Ready {
        serial: String,
        auth_session: Option<StreamAuthSession>,
        target: ReconnectTarget,
        generation: u64,
    },
    Failed {
        error: String,
        generation: u64,
    },
    ReconnectReady {
        serial: String,
        generation: u64,
    },
    ReconnectFailed {
        generation: u64,
        reason: String,
    },
}

struct App {
    mode: Mode,
    devices: Vec<AdbDevice>,
    companion_ips: HashSet<String>,
    selected: Option<String>,

    profile: Profile,
    codec: VideoCodec,
    screen_off: bool,
    audio_enabled: bool,
    record_enabled: bool,
    record_path_input: String,
    active_record_path: Option<PathBuf>,

    pair_addr: String,
    pair_code: String,
    direct_wifi_addr: String,
    companion_pin: String,

    auto_reconnect_enabled: bool,
    auto_reconnect: AutoReconnectState,
    active_target: Option<ReconnectTarget>,
    session_generation: u64,
    active_auth_session: Arc<Mutex<Option<StreamAuthSession>>>,

    scanning: bool,
    busy: Option<String>,
    message: Option<(String, bool)>,

    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    adb: Option<AdbClient>,
    adb_error: Option<String>,
    scrcpy_path: Option<PathBuf>,
    scrcpy_error: Option<String>,

    child: Option<Child>,
    child_log: Arc<Mutex<Vec<String>>>,
    last_refresh: Instant,
    last_ping: Instant,
    ping_in_flight: Arc<AtomicBool>,
    ctx: egui::Context,
    _tray: Option<TrayIcon>,
}

const TRAY_OPEN_ID: &str = "pm_tray_open";
const TRAY_QUIT_ID: &str = "pm_tray_quit";

// HWND da janela principal e PID do scrcpy, acessados pelos handlers da bandeja.
// Os handlers rodam mesmo com a janela oculta (quando o eframe não chama update()).
static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
static CHILD_PID: AtomicU32 = AtomicU32::new(0);

fn show_main_window() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
    };
    let h = MAIN_HWND.load(Ordering::SeqCst);
    if h != 0 {
        unsafe {
            ShowWindow(h as _, SW_SHOW);
            ShowWindow(h as _, SW_RESTORE);
            SetForegroundWindow(h as _);
        }
    }
}

fn hide_main_window() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
    let h = MAIN_HWND.load(Ordering::SeqCst);
    if h != 0 {
        unsafe {
            ShowWindow(h as _, SW_HIDE);
        }
    }
}

fn kill_child_by_pid() {
    let pid = CHILD_PID.swap(0, Ordering::SeqCst);
    if pid != 0 {
        let _ = Command::new("taskkill")
            .args(["/F", "/T", "/PID", &pid.to_string()])
            .creation_flags(NO_WINDOW)
            .status();
    }
}

fn install_tray_handlers(ctx: egui::Context, auth_session: Arc<Mutex<Option<StreamAuthSession>>>) {
    let ctx_menu = ctx.clone();
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if event.id == TRAY_OPEN_ID {
            show_main_window();
            ctx_menu.request_repaint();
        } else if event.id == TRAY_QUIT_ID {
            kill_child_by_pid();
            if let Some(session) = lock_resilient(&auth_session).take() {
                notify_pc_stopped_auth(&session);
            }
            std::process::exit(0);
        }
    }));

    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| match event {
        TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        }
        | TrayIconEvent::DoubleClick {
            button: MouseButton::Left,
            ..
        } => {
            show_main_window();
            ctx.request_repaint();
        }
        _ => {}
    }));
}

fn create_tray_icon() -> Option<TrayIcon> {
    let menu = Menu::new();
    let item_open = MenuItem::with_id(TRAY_OPEN_ID, "Abrir PhoneMirror", true, None);
    let item_quit = MenuItem::with_id(TRAY_QUIT_ID, "Fechar PhoneMirror", true, None);
    let _ = menu.append(&item_open);
    let _ = menu.append(&item_quit);

    // Cria um ícone 16x16 azul padrão RGBA para a bandeja do sistema
    let mut rgba = Vec::with_capacity(16 * 16 * 4);
    for y in 0..16 {
        for x in 0..16 {
            if (2..14).contains(&x) && (1..15).contains(&y) {
                if x == 2 || x == 13 || y == 1 || y == 14 {
                    rgba.extend_from_slice(&[10, 132, 255, 255]); // Borda azul iOS
                } else if y >= 11 && (7..9).contains(&x) {
                    rgba.extend_from_slice(&[255, 255, 255, 255]); // Botão home branco
                } else {
                    rgba.extend_from_slice(&[20, 20, 24, 255]); // Tela escura
                }
            } else {
                rgba.extend_from_slice(&[0, 0, 0, 0]); // Transparente
            }
        }
    }

    tray_icon::Icon::from_rgba(rgba, 16, 16)
        .ok()
        .and_then(|icon| {
            TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .with_tooltip("PhoneMirror - Clique para abrir")
                .with_icon(icon)
                .build()
                .ok()
        })
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (tx, rx) = channel();
        let ctx = cc.egui_ctx.clone();
        let active_auth_session = Arc::new(Mutex::new(None));

        // Thread dedicada para escutar anúncios e paradas autenticadas do app Android (porta 45455)
        let tx_listen = tx.clone();
        let ctx_listen = ctx.clone();
        let auth_listen = active_auth_session.clone();
        std::thread::spawn(move || {
            if let Ok(sock) = UdpSocket::bind(("0.0.0.0", PC_NOTIFY_PORT)) {
                let mut buf = [0u8; 512];
                while let Ok((len, addr)) = sock.recv_from(&mut buf) {
                    if let Ok(text) = std::str::from_utf8(&buf[..len]) {
                        let trimmed = text.trim();
                        if trimmed.starts_with("PHONEMIRROR_STOP") {
                            let session_opt = lock_resilient(&auth_listen).clone();
                            if should_accept_stop_packet(trimmed, addr.ip(), session_opt.as_ref()) {
                                let _ = tx_listen.send(Msg::PhoneStoppedStream);
                                ctx_listen.request_repaint();
                            }
                        } else if let SocketAddr::V4(src) = addr {
                            if let Some(dev) = parse_companion_packet(trimmed, *src.ip()) {
                                let _ = tx_listen.send(Msg::CompanionFound(dev));
                                ctx_listen.request_repaint();
                            }
                        }
                    }
                }
            }
        });

        // Guarda o HWND da janela para os handlers da bandeja
        if let Ok(handle) = cc.window_handle() {
            if let RawWindowHandle::Win32(w) = handle.as_raw() {
                MAIN_HWND.store(w.hwnd.get(), Ordering::SeqCst);
            }
        }
        install_tray_handlers(ctx.clone(), active_auth_session.clone());
        let tray = create_tray_icon();

        let diag = StartupDiagnostics::detect();

        let mut app = Self {
            mode: Mode::Wifi,
            devices: Vec::new(),
            companion_ips: HashSet::new(),
            selected: None,
            profile: Profile::Competitivo,
            codec: VideoCodec::H264,
            screen_off: false,
            audio_enabled: true,
            record_enabled: false,
            record_path_input: String::new(),
            active_record_path: None,
            pair_addr: String::new(),
            pair_code: String::new(),
            direct_wifi_addr: String::new(),
            companion_pin: String::new(),
            auto_reconnect_enabled: true,
            auto_reconnect: AutoReconnectState::Idle,
            active_target: None,
            session_generation: 0,
            active_auth_session,
            scanning: false,
            busy: None,
            message: None,
            tx,
            rx,
            adb: diag.adb,
            adb_error: diag.adb_error,
            scrcpy_path: diag.scrcpy_path,
            scrcpy_error: diag.scrcpy_error,
            child: None,
            child_log: Arc::new(Mutex::new(Vec::new())),
            last_refresh: Instant::now() - Duration::from_secs(60),
            last_ping: Instant::now(),
            ping_in_flight: Arc::new(AtomicBool::new(false)),
            ctx,
            _tray: tray,
        };
        if app.adb.is_some() {
            app.refresh_devices();
        }
        app
    }

    fn recheck_dependencies(&mut self) {
        let diag = StartupDiagnostics::detect();
        self.adb = diag.adb;
        self.adb_error = diag.adb_error;
        self.scrcpy_path = diag.scrcpy_path;
        self.scrcpy_error = diag.scrcpy_error;
        if self.adb.is_some() && self.scrcpy_path.is_some() {
            self.message = Some(("Componentes verificados e prontos.".into(), false));
        }
        if self.adb.is_some() {
            self.refresh_devices();
        }
    }

    /// Roda uma tarefa async em thread separada e acorda a UI ao terminar.
    fn spawn<F, Fut>(&mut self, f: F) -> bool
    where
        F: FnOnce(AdbClient, Sender<Msg>) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = ()>,
    {
        let Some(adb) = self.adb.clone() else {
            let err = self
                .adb_error
                .clone()
                .unwrap_or_else(|| format_adb_missing_error(&AdbError::NotFound));
            self.message = Some((err, true));
            return false;
        };
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                rt.block_on(f(adb, tx));
            }
            ctx.request_repaint();
        });
        true
    }

    fn refresh_devices(&mut self) {
        if self.scanning || self.adb.is_none() {
            return;
        }
        self.scanning = true;
        self.last_refresh = Instant::now();
        if !self.spawn(|adb, tx| async move {
            let (mut adb_list, companions) = tokio::join!(
                async { adb.list_devices().await.unwrap_or_default() },
                adb.scan_wifi_companions()
            );

            // Combina aparelhos descobertos com o aplicativo PhoneMirror na rede Wi-Fi
            for comp in companions {
                if let Some(existing) = adb_list.iter_mut().find(|d| d.serial == comp.serial) {
                    if comp.model.is_some() {
                        existing.model = comp.model;
                    }
                } else {
                    adb_list.push(comp);
                }
            }

            let _ = tx.send(Msg::Devices(adb_list));
        }) {
            self.scanning = false;
        }
    }

    fn pair_wifi(&mut self) {
        if self.busy.is_some() || self.child.is_some() {
            return;
        }
        let addr = self.pair_addr.trim().to_string();
        let code = self.pair_code.trim().to_string();
        let suggested_ip = match parse_ip_port(&addr) {
            Ok((host, _)) => host,
            Err(e) => {
                self.message = Some((e, true));
                return;
            }
        };
        if code.is_empty() {
            self.message = Some((
                "Informe o código de pareamento de 6 dígitos exibido no celular.".into(),
                true,
            ));
            return;
        }

        let gen = self.session_generation;
        self.message = None;
        self.busy = Some(format!("Pareando com {}...", addr));
        if !self.spawn(move |adb, tx| async move {
            match adb.pair(&addr, &code).await {
                Ok(msg) => {
                    let _ = tx.send(Msg::Paired { msg, suggested_ip });
                }
                Err(e) => {
                    let _ = tx.send(Msg::Failed {
                        error: e.to_string(),
                        generation: gen,
                    });
                }
            }
        }) {
            self.busy = None;
        }
    }

    fn connect_direct_wifi(&mut self) {
        if self.busy.is_some() || self.child.is_some() {
            return;
        }
        let (ip, port) = match parse_ip_port(&self.direct_wifi_addr) {
            Ok(parsed) => parsed,
            Err(e) => {
                self.message = Some((e, true));
                return;
            }
        };
        if !self.ensure_ready_for_connect() {
            return;
        }

        self.auto_reconnect.cancel();
        self.session_generation += 1;
        let gen = self.session_generation;
        self.clear_auth_session_async();

        let serial = format!("{}:{}", ip, port);
        self.selected = Some(serial.clone());
        self.message = None;
        self.busy = Some(format!("Conectando a {}...", serial));

        if !self.spawn(move |adb, tx| async move {
            match adb.connect_tcp(&ip, port).await {
                Ok(_) => {
                    let _ = tx.send(Msg::Ready {
                        serial: serial.clone(),
                        auth_session: None,
                        target: ReconnectTarget::Wifi { serial, ip, port },
                        generation: gen,
                    });
                }
                Err(e) => {
                    let _ = tx.send(Msg::Failed {
                        error: format!("Não foi possível conectar a {}:{}: {}", ip, port, e),
                        generation: gen,
                    });
                }
            }
        }) {
            self.busy = None;
        }
    }

    fn ensure_ready_for_connect(&mut self) -> bool {
        if self.adb.is_none() {
            let err = self
                .adb_error
                .clone()
                .unwrap_or_else(|| format_adb_missing_error(&AdbError::NotFound));
            self.message = Some((err, true));
            return false;
        }
        if self.scrcpy_path.is_none() {
            match resolve_scrcpy_path() {
                Ok(p) => {
                    self.scrcpy_path = Some(p);
                    self.scrcpy_error = None;
                }
                Err(err) => {
                    self.scrcpy_error = Some(err.clone());
                    self.message = Some((err, true));
                    return false;
                }
            }
        }
        true
    }

    fn clear_auth_session_async(&self) {
        if let Some(prev) = lock_resilient(&self.active_auth_session).take() {
            std::thread::spawn(move || notify_pc_stopped_auth(&prev));
        }
    }

    fn connect_device(&mut self, serial: String) {
        if self.busy.is_some() || self.child.is_some() {
            return;
        }
        if !self.ensure_ready_for_connect() {
            return;
        }

        self.selected = Some(serial.clone());
        self.message = None;

        let dev = self.devices.iter().find(|d| d.serial == serial);
        let dev_name = dev
            .and_then(|d| d.model.clone())
            .unwrap_or_else(|| serial.clone());
        let dev_state = dev.map(|d| d.state.as_str()).unwrap_or("");

        let usb_helper_serial = self
            .devices
            .iter()
            .find(|d| !d.is_wireless && d.state == "device")
            .map(|d| d.serial.clone());

        if serial.contains(':') {
            let Ok((ip, port)) = parse_ip_port(&serial) else {
                self.message = Some(("Endereço Wi-Fi inválido.".into(), true));
                return;
            };
            let needs_companion =
                dev_state == "companion" || (port == 5555 && self.companion_ips.contains(&ip));

            if !needs_companion {
                self.auto_reconnect.cancel();
                self.session_generation += 1;
                let gen = self.session_generation;
                self.clear_auth_session_async();
                self.busy = Some(format!("Conectando a {}...", dev_name));
                let target_serial = serial.clone();
                if !self.spawn(move |adb, tx| async move {
                    match adb.connect_tcp(&ip, port).await {
                        Ok(_) => {
                            let _ = tx.send(Msg::Ready {
                                serial: target_serial.clone(),
                                auth_session: None,
                                target: ReconnectTarget::Wifi {
                                    serial: target_serial,
                                    ip,
                                    port,
                                },
                                generation: gen,
                            });
                        }
                        Err(e) => {
                            let _ = tx.send(Msg::Failed {
                                error: format!("Falha ao conectar a {}: {}", dev_name, e),
                                generation: gen,
                            });
                        }
                    }
                }) {
                    self.busy = None;
                }
                return;
            }

            if !is_valid_companion_pin(&self.companion_pin) {
                self.message = Some((
                    "Informe o PIN de segurança LAN (6 dígitos) exibido no app PhoneMirror do celular.".into(),
                    true,
                ));
                return;
            }

            self.auto_reconnect.cancel();
            self.session_generation += 1;
            let gen = self.session_generation;
            self.clear_auth_session_async();

            let pin = self.companion_pin.trim().to_string();
            let ip_auth = ip.trim_matches(|c| c == '[' || c == ']').to_string();
            self.busy = Some(format!("Aceite a transmissão na tela de {}...", dev_name));

            if !self.spawn(move |adb, tx| async move {
                let auth_res = tokio::task::spawn_blocking(move || {
                    request_stream_authorization_with_pin(&ip_auth, &pin)
                })
                .await;

                let session = match auth_res {
                    Ok(Ok(session)) => session,
                    Ok(Err(e)) => {
                        let _ = tx.send(Msg::Failed {
                            error: e.to_string(),
                            generation: gen,
                        });
                        return;
                    }
                    Err(_) => {
                        let _ = tx.send(Msg::Failed {
                            error: "Falha ao aguardar autorização do celular.".into(),
                            generation: gen,
                        });
                        return;
                    }
                };

                if let Some(usb_s) = usb_helper_serial {
                    let _ = adb.enable_tcpip(Some(&usb_s), port).await;
                }

                match adb.connect_tcp(&ip, port).await {
                    Ok(_) => {
                        let target_serial = format!("{}:{}", ip, port);
                        let _ = tx.send(Msg::Ready {
                            serial: target_serial.clone(),
                            auth_session: Some(session),
                            target: ReconnectTarget::Wifi {
                                serial: target_serial,
                                ip,
                                port,
                            },
                            generation: gen,
                        });
                    }
                    Err(_) => {
                        notify_pc_stopped_auth(&session);
                        let _ = tx.send(Msg::Failed {
                            error: format!(
                                "Não foi possível conectar a {}. Ative a Depuração Wi-Fi (porta 5555) nas Opções do desenvolvedor.",
                                dev_name
                            ),
                            generation: gen,
                        });
                    }
                }
            }) {
                self.busy = None;
            }
        } else {
            self.auto_reconnect.cancel();
            self.session_generation += 1;
            let gen = self.session_generation;
            self.clear_auth_session_async();
            self.busy = Some(format!("Abrindo a tela de {}...", dev_name));
            let _ = self.tx.send(Msg::Ready {
                serial: serial.clone(),
                auth_session: None,
                target: ReconnectTarget::Usb { serial },
                generation: gen,
            });
        }
    }

    fn launch(&mut self, serial: &str) -> bool {
        let Some(adb) = &self.adb else {
            let err = self
                .adb_error
                .clone()
                .unwrap_or_else(|| format_adb_missing_error(&AdbError::NotFound));
            self.message = Some((err, true));
            return false;
        };

        let scrcpy = match self
            .scrcpy_path
            .clone()
            .or_else(|| resolve_scrcpy_path().ok())
        {
            Some(p) if p.is_file() => {
                self.scrcpy_path = Some(p.clone());
                self.scrcpy_error = None;
                p
            }
            _ => {
                let err = resolve_scrcpy_path()
                    .err()
                    .unwrap_or_else(|| SCRCPY_NOT_FOUND_MSG.to_string());
                self.scrcpy_path = None;
                self.scrcpy_error = Some(err.clone());
                self.message = Some((err, true));
                return false;
            }
        };

        let record_path = if self.record_enabled && !self.record_path_input.trim().is_empty() {
            Some(PathBuf::from(self.record_path_input.trim()))
        } else {
            None
        };
        let config = ScrcpyLaunchConfig {
            serial: serial.to_string(),
            profile: self.profile,
            codec: self.codec,
            screen_off: self.screen_off,
            audio_enabled: self.audio_enabled,
            record_enabled: self.record_enabled,
            record_path,
        };

        let (args, resolved_record_path) = match build_scrcpy_args_with_fallback(
            &config,
            &default_record_dir(),
            current_unix_secs(),
        ) {
            Ok(built) => built,
            Err(e) => {
                self.message = Some((e, true));
                return false;
            }
        };

        if let Some(ref rec_path) = resolved_record_path {
            if let Some(parent) = rec_path.parent() {
                if !parent.as_os_str().is_empty() {
                    if let Err(e) = std::fs::create_dir_all(parent) {
                        self.message = Some((
                            format!(
                                "Não foi possível criar a pasta de gravação ({}): {}",
                                parent.display(),
                                e
                            ),
                            true,
                        ));
                        return false;
                    }
                }
            }
        }

        let mut cmd = Command::new(&scrcpy);
        cmd.env("ADB", adb.get_adb_path())
            .args(&args)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .creation_flags(NO_WINDOW);

        match cmd.spawn() {
            Ok(mut child) => {
                let log = self.child_log.clone();
                clear_log(&log);
                if let Some(err) = child.stderr.take() {
                    std::thread::spawn(move || {
                        for line in BufReader::new(err).lines().map_while(Result::ok) {
                            push_log_line(&log, line);
                        }
                    });
                }
                CHILD_PID.store(child.id(), Ordering::SeqCst);
                self.child = Some(child);
                self.active_record_path = resolved_record_path.clone();
                let msg = match resolved_record_path {
                    Some(p) => format!("Tela do celular aberta. Gravando MP4 em: {}", p.display()),
                    None => "Tela do celular aberta.".to_string(),
                };
                self.message = Some((msg, false));
                true
            }
            Err(e) => {
                self.message = Some((
                    format!("Falha ao iniciar o scrcpy ({}): {}", scrcpy.display(), e),
                    true,
                ));
                false
            }
        }
    }

    fn stop(&mut self) {
        self.session_generation += 1;
        self.auto_reconnect.cancel();
        self.active_target = None;
        self.busy = None;

        CHILD_PID.store(0, Ordering::SeqCst);
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let rec_note = self
                .active_record_path
                .take()
                .map(|p| format!(" Gravação salva em: {}", p.display()))
                .unwrap_or_default();
            self.message = Some((format!("Desconectado.{}", rec_note), false));
        }
        self.clear_auth_session_async();
    }

    fn cancel_reconnect(&mut self) {
        self.session_generation += 1;
        self.auto_reconnect.cancel();
        self.active_target = None;
        self.clear_auth_session_async();
        self.message = Some(("Reconexão automática cancelada.".into(), false));
    }

    fn spawn_reconnect_attempt(&mut self, target: ReconnectTarget, generation: u64) {
        if !self.spawn(move |adb, tx| async move {
            match target {
                ReconnectTarget::Wifi { serial, ip, port } => {
                    match tokio::time::timeout(Duration::from_secs(5), adb.connect_tcp(&ip, port))
                        .await
                    {
                        Ok(Ok(_)) => {
                            let _ = tx.send(Msg::ReconnectReady { serial, generation });
                        }
                        Ok(Err(e)) => {
                            let _ = tx.send(Msg::ReconnectFailed {
                                generation,
                                reason: e.to_string(),
                            });
                        }
                        Err(_) => {
                            let _ = tx.send(Msg::ReconnectFailed {
                                generation,
                                reason: "Tempo esgotado ao tentar reconectar via Wi-Fi.".into(),
                            });
                        }
                    }
                }
                ReconnectTarget::Usb { serial } => match adb.list_devices().await {
                    Ok(devs)
                        if devs
                            .iter()
                            .any(|d| d.serial == serial && d.state == "device") =>
                    {
                        let _ = tx.send(Msg::ReconnectReady { serial, generation });
                    }
                    Ok(_) => {
                        let _ = tx.send(Msg::ReconnectFailed {
                            generation,
                            reason: "Dispositivo USB ainda não disponível.".into(),
                        });
                    }
                    Err(e) => {
                        let _ = tx.send(Msg::ReconnectFailed {
                            generation,
                            reason: e.to_string(),
                        });
                    }
                },
            }
        }) {
            self.cancel_reconnect();
        }
    }

    fn poll(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Devices(list) => {
                    self.scanning = false;
                    for d in &list {
                        if d.state == "companion" {
                            if let Some((ip, _)) = d.serial.split_once(':') {
                                self.companion_ips.insert(ip.to_string());
                            }
                        }
                    }
                    self.devices = dedupe_devices(list);
                    let available: Vec<_> = self
                        .devices
                        .iter()
                        .filter(|d| d.state == "device" || d.state == "companion")
                        .collect();
                    if !available
                        .iter()
                        .any(|d| Some(&d.serial) == self.selected.as_ref())
                    {
                        self.selected = available.first().map(|d| d.serial.clone());
                    }
                }
                Msg::CompanionFound(comp) => {
                    if let Some((ip, _)) = comp.serial.split_once(':') {
                        self.companion_ips.insert(ip.to_string());
                    }
                    if let Some(existing) =
                        self.devices.iter_mut().find(|d| d.serial == comp.serial)
                    {
                        if comp.model.is_some() {
                            existing.model = comp.model;
                        }
                    } else {
                        if self.selected.is_none() {
                            self.selected = Some(comp.serial.clone());
                        }
                        self.devices.push(comp);
                        self.devices = dedupe_devices(std::mem::take(&mut self.devices));
                    }
                }
                Msg::PhoneStoppedStream => {
                    self.session_generation += 1;
                    self.auto_reconnect.cancel();
                    self.active_target = None;
                    *lock_resilient(&self.active_auth_session) = None;

                    CHILD_PID.store(0, Ordering::SeqCst);
                    if let Some(mut c) = self.child.take() {
                        let _ = c.kill();
                    }
                    self.active_record_path = None;
                    self.busy = None;
                    self.message = Some(("Transmissão desativada pelo celular.".into(), false));
                }
                Msg::Paired { msg, suggested_ip } => {
                    self.busy = None;
                    self.pair_code.clear();
                    if self.direct_wifi_addr.trim().is_empty() && !suggested_ip.is_empty() {
                        self.direct_wifi_addr = format!("{}:", suggested_ip);
                    }
                    self.message = Some((
                        format!(
                            "Pareado com sucesso! Agora preencha a porta de conexão e clique em Conectar IP. ({})",
                            msg
                        ),
                        false,
                    ));
                    self.refresh_devices();
                }
                Msg::Ready {
                    serial,
                    auth_session,
                    target,
                    generation,
                } => {
                    if generation != self.session_generation {
                        if let Some(session) = auth_session {
                            std::thread::spawn(move || notify_pc_stopped_auth(&session));
                        }
                        continue;
                    }
                    self.busy = None;
                    self.active_target = Some(target);
                    *lock_resilient(&self.active_auth_session) = auth_session;
                    if !self.launch(&serial) {
                        self.active_target = None;
                        self.clear_auth_session_async();
                    }
                    self.refresh_devices();
                }
                Msg::Failed { error, generation } => {
                    if generation != self.session_generation {
                        continue;
                    }
                    self.busy = None;
                    self.message = Some((error, true));
                }
                Msg::ReconnectReady { serial, generation } => {
                    if generation != self.session_generation
                        || !matches!(self.auto_reconnect, AutoReconnectState::Attempting { .. })
                    {
                        continue;
                    }
                    if self.scrcpy_path.is_none() && resolve_scrcpy_path().is_err() {
                        self.cancel_reconnect();
                        self.message = Some((SCRCPY_NOT_FOUND_MSG.to_string(), true));
                        continue;
                    }
                    if self.launch(&serial) {
                        self.auto_reconnect.on_attempt_succeeded(generation);
                    } else {
                        match self
                            .auto_reconnect
                            .on_attempt_failed(Instant::now(), generation)
                        {
                            ReconnectFailureOutcome::Exhausted { max_attempts } => {
                                self.active_target = None;
                                self.clear_auth_session_async();
                                self.message = Some((
                                    format!(
                                        "Reconexão automática falhou após {} tentativas.",
                                        max_attempts
                                    ),
                                    true,
                                ));
                            }
                            ReconnectFailureOutcome::ScheduledRetry { .. }
                            | ReconnectFailureOutcome::Ignored => {}
                        }
                    }
                }
                Msg::ReconnectFailed { generation, reason } => {
                    if generation != self.session_generation {
                        continue;
                    }
                    match self
                        .auto_reconnect
                        .on_attempt_failed(Instant::now(), generation)
                    {
                        ReconnectFailureOutcome::Exhausted { max_attempts } => {
                            self.active_target = None;
                            self.clear_auth_session_async();
                            self.message = Some((
                                format!(
                                    "Reconexão automática falhou após {} tentativas ({}).",
                                    max_attempts, reason
                                ),
                                true,
                            ));
                        }
                        ReconnectFailureOutcome::ScheduledRetry { .. }
                        | ReconnectFailureOutcome::Ignored => {}
                    }
                }
            }
        }

        if let Some(child) = self.child.as_mut() {
            if let Ok(Some(status)) = child.try_wait() {
                CHILD_PID.store(0, Ordering::SeqCst);
                self.child = None;
                let rec_note = self
                    .active_record_path
                    .take()
                    .map(|p| format!(" Gravação salva em: {}", p.display()))
                    .unwrap_or_default();

                if status.success() {
                    self.active_target = None;
                    self.auto_reconnect.cancel();
                    self.clear_auth_session_async();
                    self.message = Some((format!("Sessão encerrada.{}", rec_note), false));
                    self.refresh_devices();
                } else {
                    let log = snapshot_log(&self.child_log);
                    if should_trigger_reconnect(self.auto_reconnect_enabled, false, false, false) {
                        if let Some(target) = self.active_target.clone() {
                            self.auto_reconnect.on_unexpected_exit(
                                Instant::now(),
                                true,
                                target,
                                self.session_generation,
                            );
                            self.message = Some((
                                format!("{} Reconectando automaticamente...", friendly_error(&log)),
                                true,
                            ));
                        } else {
                            self.clear_auth_session_async();
                            self.message =
                                Some((format!("{}{}", friendly_error(&log), rec_note), true));
                            self.refresh_devices();
                        }
                    } else {
                        self.active_target = None;
                        self.clear_auth_session_async();
                        self.message =
                            Some((format!("{}{}", friendly_error(&log), rec_note), true));
                        self.refresh_devices();
                    }
                }
            }
        }

        if (self.child.is_some() || !self.auto_reconnect.is_idle())
            && self.last_ping.elapsed() > Duration::from_millis(1200)
        {
            self.last_ping = Instant::now();
            if let Some(session) = lock_resilient(&self.active_auth_session).clone() {
                if !self.ping_in_flight.swap(true, Ordering::SeqCst) {
                    let tx = self.tx.clone();
                    let ctx = self.ctx.clone();
                    let in_flight = self.ping_in_flight.clone();
                    std::thread::spawn(move || {
                        if check_phone_stopped_auth(&session) {
                            let _ = tx.send(Msg::PhoneStoppedStream);
                            ctx.request_repaint();
                        }
                        in_flight.store(false, Ordering::SeqCst);
                    });
                }
            }
        }

        if self.child.is_none() && self.busy.is_none() {
            if let Some((target, _attempt, _max, gen)) =
                self.auto_reconnect.poll_due(Instant::now())
            {
                self.spawn_reconnect_attempt(target, gen);
            }
        }

        if self.adb.is_some()
            && self.child.is_none()
            && self.busy.is_none()
            && self.auto_reconnect.is_idle()
            && self.last_refresh.elapsed() > Duration::from_secs(3)
        {
            self.refresh_devices();
        }
    }
}

// ---------- UI ----------

const BG: Color32 = Color32::from_rgb(28, 28, 30);
const CARD: Color32 = Color32::from_rgb(44, 44, 46);
const BORDER: Color32 = Color32::from_rgb(58, 58, 60);
const BLUE: Color32 = Color32::from_rgb(10, 132, 255);
const GREEN: Color32 = Color32::from_rgb(48, 209, 88);
const RED: Color32 = Color32::from_rgb(255, 69, 58);
const ORANGE: Color32 = Color32::from_rgb(255, 159, 10);
const TEXT: Color32 = Color32::from_rgb(245, 245, 247);
const MUTED: Color32 = Color32::from_rgb(152, 152, 157);

struct BtnStyle {
    fill: Color32,
    text_color: Color32,
    font_size: f32,
    radius: f32,
    enabled: bool,
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(12.0)
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
            add(ui);
        });
}

fn row(ui: &mut egui::Ui, label: &str, right: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(14.0).color(TEXT));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right);
    });
}

fn centered_btn(ui: &mut egui::Ui, label: &str, size: Vec2, style: BtnStyle) -> bool {
    let sense = if style.enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    if ui.is_rect_visible(rect) {
        let bg = if !style.enabled {
            style.fill.gamma_multiply(0.5)
        } else if resp.is_pointer_button_down_on() {
            style.fill.gamma_multiply(0.85)
        } else if resp.hovered() {
            style.fill.gamma_multiply(1.08)
        } else {
            style.fill
        };
        if bg != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, style.radius, bg);
        }
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::new(style.font_size, egui::FontFamily::Proportional),
            style.text_color,
        );
    }
    style.enabled && resp.clicked()
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        if !self.auto_reconnect.is_idle() {
            ctx.request_repaint_after(Duration::from_millis(200));
        } else {
            ctx.request_repaint_after(Duration::from_millis(500));
        }

        // Clicar no 'X' esconde a janela na bandeja em vez de encerrar o app
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            hide_main_window();
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::same(22)))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 10.0);

                // Cabeçalho
                ui.horizontal(|ui| {
                    ui.label(RichText::new("PhoneMirror").size(24.0).color(TEXT).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (c, t) = if self.child.is_some() {
                            (GREEN, "Espelhando")
                        } else if !self.auto_reconnect.is_idle() {
                            (ORANGE, "Reconectando")
                        } else if self.busy.is_some() {
                            (ORANGE, "Conectando")
                        } else if self.adb.is_none() || self.scrcpy_path.is_none() {
                            (RED, "Dependência ausente")
                        } else if self.selected.is_some() {
                            (GREEN, "Celular pronto")
                        } else {
                            (MUTED, "Sem celular")
                        };
                        ui.label(RichText::new(t).size(12.0).color(MUTED));
                        let (dot_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(9.0), egui::Sense::hover());
                        ui.painter().circle_filled(dot_rect.center(), 4.2, c);
                    });
                });

                // Banner recuperável quando ADB ou scrcpy estiverem ausentes
                if self.adb_error.is_some() || self.scrcpy_error.is_some() {
                    let adb_err = self.adb_error.clone();
                    let scrcpy_err = self.scrcpy_error.clone();
                    let mut recheck = false;
                    egui::Frame::new()
                        .fill(Color32::from_rgb(56, 30, 30))
                        .stroke(Stroke::new(1.2_f32, RED))
                        .corner_radius(12.0)
                        .inner_margin(egui::Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new("Componentes necessários não encontrados")
                                    .size(13.5)
                                    .strong()
                                    .color(RED),
                            );
                            if let Some(err) = adb_err {
                                ui.label(RichText::new(err).size(12.0).color(TEXT));
                            }
                            if let Some(err) = scrcpy_err {
                                ui.label(RichText::new(err).size(12.0).color(TEXT));
                            }
                            if centered_btn(
                                ui,
                                "Verificar novamente",
                                Vec2::new(150.0, 30.0),
                                BtnStyle {
                                    fill: BLUE,
                                    text_color: Color32::WHITE,
                                    font_size: 12.5,
                                    radius: 8.0,
                                    enabled: true,
                                },
                            ) {
                                recheck = true;
                            }
                        });
                    if recheck {
                        self.recheck_dependencies();
                    }
                }

                // Seletor segmentado
                egui::Frame::new()
                    .fill(Color32::from_rgb(36, 36, 38))
                    .corner_radius(10.0)
                    .inner_margin(egui::Margin::same(3))
                    .show(ui, |ui| {
                        ui.columns(2, |cols| {
                            for (i, (m, label)) in [(Mode::Wifi, "Wi-Fi"), (Mode::Usb, "Cabo USB")]
                                .into_iter()
                                .enumerate()
                            {
                                let on = self.mode == m;
                                let w = cols[i].available_width();
                                if centered_btn(
                                    &mut cols[i],
                                    label,
                                    Vec2::new(w, 32.0),
                                    BtnStyle {
                                        fill: if on { BLUE } else { Color32::TRANSPARENT },
                                        text_color: if on { Color32::WHITE } else { MUTED },
                                        font_size: 13.5,
                                        radius: 8.0,
                                        enabled: true,
                                    },
                                ) {
                                    self.mode = m;
                                    self.message = None;
                                }
                            }
                        });
                    });

                let scroll_max_h = (ui.available_height() - 52.0).max(160.0);
                egui::ScrollArea::vertical()
                    .max_height(scroll_max_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 10.0);

                        match self.mode {
                            Mode::Wifi => {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Aparelhos no Wi-Fi")
                                            .size(14.0)
                                            .strong()
                                            .color(TEXT),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let scan_btn = egui::Button::new(
                                                RichText::new(if self.scanning {
                                                    "Varrendo..."
                                                } else {
                                                    "🔍 Varredura"
                                                })
                                                .size(12.0)
                                                .strong()
                                                .color(Color32::WHITE),
                                            )
                                            .fill(Color32::from_rgb(58, 58, 62))
                                            .stroke(Stroke::NONE)
                                            .corner_radius(8.0);
                                            if ui
                                                .add_enabled(
                                                    !self.scanning && self.adb.is_some(),
                                                    scan_btn,
                                                )
                                                .clicked()
                                            {
                                                self.refresh_devices();
                                            }
                                            if self.scanning {
                                                ui.spinner();
                                            }
                                        },
                                    );
                                });

                                let available: Vec<AdbDevice> = self
                                    .devices
                                    .iter()
                                    .filter(|d| d.state == "device" || d.state == "companion")
                                    .cloned()
                                    .collect();

                                if available.is_empty() {
                                    card(ui, |ui| {
                                        ui.vertical_centered(|ui| {
                                            ui.add_space(4.0);
                                            ui.label(
                                                RichText::new(if self.scanning {
                                                    "Procurando aparelhos no Wi-Fi..."
                                                } else {
                                                    "Nenhum aparelho detectado ainda"
                                                })
                                                .size(14.0)
                                                .color(MUTED),
                                            );
                                            ui.label(
                                                RichText::new(
                                                    "Use o app PhoneMirror ou pareie abaixo via Depuração por Wi-Fi.",
                                                )
                                                .size(12.0)
                                                .color(MUTED),
                                            );
                                            ui.add_space(4.0);
                                        });
                                    });
                                } else {
                                    let mut connect_target: Option<String> = None;

                                    for d in &available {
                                        let name = d
                                            .model
                                            .clone()
                                            .unwrap_or_else(|| "Android".into())
                                            .replace('_', " ");
                                        let serial = d.serial.clone();
                                        let is_current =
                                            self.selected.as_deref() == Some(&d.serial);
                                        let is_connected = self.child.is_some() && is_current;

                                        egui::Frame::new()
                                            .fill(CARD)
                                            .stroke(Stroke::new(
                                                if is_current { 1.5_f32 } else { 1.0_f32 },
                                                if is_current { BLUE } else { BORDER },
                                            ))
                                            .corner_radius(12.0)
                                            .inner_margin(egui::Margin::symmetric(16, 12))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.label(RichText::new("📱").size(22.0));
                                                    ui.vertical(|ui| {
                                                        ui.label(
                                                            RichText::new(&name)
                                                                .size(15.0)
                                                                .strong()
                                                                .color(TEXT),
                                                        );
                                                        let subtext = if d.state == "companion" {
                                                            "PhoneMirror App • Wi-Fi (PIN)"
                                                        } else if d.is_wireless {
                                                            "Depuração Wi-Fi Pronta"
                                                        } else {
                                                            "Conectado via Cabo"
                                                        };
                                                        ui.label(
                                                            RichText::new(subtext)
                                                                .size(12.0)
                                                                .color(GREEN),
                                                        );
                                                    });

                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            if is_connected {
                                                                if centered_btn(
                                                                    ui,
                                                                    "Desconectar",
                                                                    Vec2::new(104.0, 34.0),
                                                                    BtnStyle {
                                                                        fill: RED,
                                                                        text_color: Color32::WHITE,
                                                                        font_size: 13.5,
                                                                        radius: 8.0,
                                                                        enabled: true,
                                                                    },
                                                                ) {
                                                                    self.stop();
                                                                }
                                                            } else {
                                                                let is_this_busy =
                                                                    self.busy.is_some()
                                                                        && is_current;
                                                                let btn_label = if is_this_busy {
                                                                    "Conectando..."
                                                                } else {
                                                                    "Conectar"
                                                                };
                                                                if centered_btn(
                                                                    ui,
                                                                    btn_label,
                                                                    Vec2::new(98.0, 34.0),
                                                                    BtnStyle {
                                                                        fill: BLUE,
                                                                        text_color: Color32::WHITE,
                                                                        font_size: 13.5,
                                                                        radius: 8.0,
                                                                        enabled: self
                                                                            .busy
                                                                            .is_none()
                                                                            && self.child.is_none()
                                                                            && self.adb.is_some(),
                                                                    },
                                                                ) {
                                                                    connect_target = Some(serial);
                                                                }
                                                            }
                                                        },
                                                    );
                                                });
                                            });
                                    }

                                    if let Some(target) = connect_target {
                                        self.connect_device(target);
                                    }
                                }

                                if self.devices.iter().any(|d| d.state == "unauthorized") {
                                    ui.label(
                                        RichText::new("Toque em \"Permitir\" na tela do celular para autorizar a conexão.")
                                            .size(12.0)
                                            .color(ORANGE),
                                    );
                                }

                                // Card: Pareamento Wi-Fi (Android 11+), Conexão Direta & PIN LAN
                                let mut trigger_pair = false;
                                let mut trigger_direct = false;
                                let controls_idle =
                                    self.busy.is_none() && self.child.is_none() && self.adb.is_some();

                                card(ui, |ui| {
                                    ui.label(
                                        RichText::new("Pareamento Wi-Fi (Android 11+ sem cabo)")
                                            .size(13.5)
                                            .strong()
                                            .color(TEXT),
                                    );
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.pair_addr)
                                                .desired_width(190.0)
                                                .hint_text("IP:Porta pareamento"),
                                        );
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.pair_code)
                                                .desired_width(88.0)
                                                .hint_text("Código"),
                                        );
                                        if centered_btn(
                                            ui,
                                            "Parear",
                                            Vec2::new(76.0, 28.0),
                                            BtnStyle {
                                                fill: BLUE,
                                                text_color: Color32::WHITE,
                                                font_size: 12.5,
                                                radius: 7.0,
                                                enabled: controls_idle,
                                            },
                                        ) {
                                            trigger_pair = true;
                                        }
                                    });

                                    ui.separator();

                                    ui.label(
                                        RichText::new("Conexão Direta (IP:Porta)")
                                            .size(13.0)
                                            .strong()
                                            .color(TEXT),
                                    );
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.direct_wifi_addr)
                                                .desired_width(250.0)
                                                .hint_text("192.168.1.50:39815"),
                                        );
                                        if centered_btn(
                                            ui,
                                            "Conectar IP",
                                            Vec2::new(112.0, 28.0),
                                            BtnStyle {
                                                fill: BLUE,
                                                text_color: Color32::WHITE,
                                                font_size: 12.5,
                                                radius: 7.0,
                                                enabled: controls_idle,
                                            },
                                        ) {
                                            trigger_direct = true;
                                        }
                                    });

                                    ui.separator();

                                    row(ui, "PIN de Segurança LAN (App PhoneMirror)", |ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.companion_pin)
                                                .desired_width(96.0)
                                                .hint_text("6 dígitos"),
                                        );
                                    });
                                });

                                if trigger_pair {
                                    self.pair_wifi();
                                }
                                if trigger_direct {
                                    self.connect_direct_wifi();
                                }
                            }
                            Mode::Usb => {
                                let usb = self.devices.iter().find(|d| !d.is_wireless);
                                match usb {
                                    Some(d) => {
                                        let name = d
                                            .model
                                            .clone()
                                            .unwrap_or_else(|| "Android".into())
                                            .replace('_', " ");
                                        let is_authorized = d.state == "device";
                                        let is_connected = self.child.is_some()
                                            && self.selected.as_deref() == Some(&d.serial);
                                        let serial = d.serial.clone();

                                        egui::Frame::new()
                                            .fill(CARD)
                                            .stroke(Stroke::new(1.0_f32, BORDER))
                                            .corner_radius(12.0)
                                            .inner_margin(egui::Margin::symmetric(16, 12))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.label(RichText::new("🔌").size(22.0));
                                                    ui.vertical(|ui| {
                                                        ui.label(
                                                            RichText::new(&name)
                                                                .size(15.0)
                                                                .strong()
                                                                .color(TEXT),
                                                        );
                                                        let (sub, color) = if is_authorized {
                                                            ("Cabo USB Pronto", GREEN)
                                                        } else {
                                                            ("Autorize no celular", ORANGE)
                                                        };
                                                        ui.label(
                                                            RichText::new(sub)
                                                                .size(12.0)
                                                                .color(color),
                                                        );
                                                    });

                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            if is_connected {
                                                                if centered_btn(
                                                                    ui,
                                                                    "Desconectar",
                                                                    Vec2::new(104.0, 34.0),
                                                                    BtnStyle {
                                                                        fill: RED,
                                                                        text_color: Color32::WHITE,
                                                                        font_size: 13.5,
                                                                        radius: 8.0,
                                                                        enabled: true,
                                                                    },
                                                                ) {
                                                                    self.stop();
                                                                }
                                                            } else if centered_btn(
                                                                ui,
                                                                "Conectar",
                                                                Vec2::new(98.0, 34.0),
                                                                BtnStyle {
                                                                    fill: BLUE,
                                                                    text_color: Color32::WHITE,
                                                                    font_size: 13.5,
                                                                    radius: 8.0,
                                                                    enabled: is_authorized
                                                                        && self.busy.is_none()
                                                                        && self.adb.is_some(),
                                                                },
                                                            ) {
                                                                self.connect_device(serial);
                                                            }
                                                        },
                                                    );
                                                });
                                            });
                                    }
                                    None => {
                                        card(ui, |ui| {
                                            row(ui, "Nenhum celular no cabo USB", |ui| {
                                                ui.label(
                                                    RichText::new("Conecte via cabo")
                                                        .size(13.0)
                                                        .color(MUTED),
                                                );
                                            });
                                        });
                                    }
                                }
                                ui.label(
                                    RichText::new("Ligue a Depuração USB nas Opções do desenvolvedor e toque em \"Permitir\" no celular.")
                                        .size(12.0)
                                        .color(MUTED),
                                );
                            }
                        }

                        // Preferências de Mídia, Perfil, Gravação & Reconexão
                        card(ui, |ui| {
                            row(ui, "Perfil", |ui| {
                                ui.selectable_value(
                                    &mut self.profile,
                                    Profile::Economia,
                                    "Economia 30",
                                );
                                ui.selectable_value(
                                    &mut self.profile,
                                    Profile::Produtividade,
                                    "Produt. 60",
                                );
                                ui.selectable_value(
                                    &mut self.profile,
                                    Profile::Competitivo,
                                    "Compet. 120",
                                );
                            });
                            ui.label(
                                RichText::new(format!(
                                    "{} • {} • máx {}p",
                                    self.profile.label(),
                                    self.profile.video_bit_rate(),
                                    self.profile.max_size()
                                ))
                                .size(11.5)
                                .color(MUTED),
                            );
                            ui.separator();
                            row(ui, "Codec de vídeo", |ui| {
                                ui.selectable_value(&mut self.codec, VideoCodec::Av1, "AV1");
                                ui.selectable_value(&mut self.codec, VideoCodec::H265, "H.265");
                                ui.selectable_value(&mut self.codec, VideoCodec::H264, "H.264");
                            });
                            ui.separator();
                            row(ui, "Áudio (Android 11+)", |ui| {
                                ui.checkbox(&mut self.audio_enabled, "");
                            });
                            row(ui, "Apagar tela do celular", |ui| {
                                ui.checkbox(&mut self.screen_off, "");
                            });
                            row(ui, "Reconexão automática", |ui| {
                                ui.checkbox(&mut self.auto_reconnect_enabled, "");
                            });
                            ui.separator();
                            row(ui, "Gravar tela (MP4)", |ui| {
                                ui.checkbox(&mut self.record_enabled, "");
                            });
                            if self.record_enabled {
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.record_path_input)
                                            .desired_width(305.0)
                                            .hint_text("Padrão: Vídeos\\PhoneMirror\\PhoneMirror_<ts>.mp4"),
                                    );
                                    if centered_btn(
                                        ui,
                                        "Padrão",
                                        Vec2::new(68.0, 26.0),
                                        BtnStyle {
                                            fill: Color32::from_rgb(58, 58, 62),
                                            text_color: Color32::WHITE,
                                            font_size: 12.0,
                                            radius: 6.0,
                                            enabled: true,
                                        },
                                    ) {
                                        self.record_path_input.clear();
                                    }
                                });
                            }
                        });

                        // Banner de reconexão automática ativa
                        if let Some(status_txt) = self.auto_reconnect.status_text(Instant::now()) {
                            let mut cancel = false;
                            card(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(RichText::new(status_txt).size(13.0).color(ORANGE));
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if centered_btn(
                                                ui,
                                                "Cancelar",
                                                Vec2::new(86.0, 28.0),
                                                BtnStyle {
                                                    fill: RED,
                                                    text_color: Color32::WHITE,
                                                    font_size: 12.5,
                                                    radius: 7.0,
                                                    enabled: true,
                                                },
                                            ) {
                                                cancel = true;
                                            }
                                        },
                                    );
                                });
                            });
                            if cancel {
                                self.cancel_reconnect();
                            }
                        }

                        // Status
                        if let Some(b) = &self.busy {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(RichText::new(b).size(13.0).color(MUTED));
                            });
                        } else if let Some((m, err)) = &self.message {
                            ui.label(
                                RichText::new(m)
                                    .size(13.0)
                                    .color(if *err { RED } else { GREEN }),
                            );
                        }

                        // Botão desconectar global (quando uma sessão de espelhamento estiver ativa)
                        if self.child.is_some() {
                            let full_w = ui.available_width();
                            if centered_btn(
                                ui,
                                "Desconectar Sessão",
                                Vec2::new(full_w, 42.0),
                                BtnStyle {
                                    fill: RED,
                                    text_color: Color32::WHITE,
                                    font_size: 15.5,
                                    radius: 12.0,
                                    enabled: true,
                                },
                            ) {
                                self.stop();
                            }
                        }
                    });

                // Rodapé de Créditos (100% centralizado)
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                    ui.add_space(4.0);
                    let total_w = ui.available_width();
                    let links_w = 324.0;
                    ui.allocate_ui_with_layout(
                        Vec2::new(total_w, 20.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.add_space(((total_w - links_w) * 0.5).max(0.0));
                            ui.hyperlink_to(
                                RichText::new("🐙 GitHub (@Rafael-Franchini)")
                                    .size(12.0)
                                    .color(BLUE),
                                "https://github.com/Rafael-Franchini",
                            );
                            ui.label(RichText::new("•").size(12.0).color(MUTED));
                            ui.hyperlink_to(
                                RichText::new("💼 LinkedIn (Rafael Franchini)")
                                    .size(12.0)
                                    .color(BLUE),
                                "https://www.linkedin.com/in/rafael-franchini-37b0a21a4/",
                            );
                        },
                    );
                    ui.label(
                        RichText::new("Desenvolvido por Rafael Franchini (R4LF)")
                            .size(11.5)
                            .color(MUTED),
                    );
                });
            });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.stop();
    }
}

fn main() -> Result<(), eframe::Error> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([520.0, 760.0])
            .with_min_inner_size([460.0, 560.0])
            .with_title("PhoneMirror"),
        ..Default::default()
    };
    eframe::run_native(
        "PhoneMirror",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}
