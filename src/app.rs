//! 메뉴 막대 아이콘과 메뉴. 상태 확인과 도우미 통신은 작업 스레드가 맡는다.

use std::error::Error;
use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use dontsleep::icon;
use dontsleep::macos::controller::{Controller, Device, View};
use dontsleep::macos::sensors::{self, Reading};
use dontsleep::macos::{activity, client, installer, login};
use dontsleep::protocol::{Request, Response, SOCKET};
use dontsleep::settings::{self, BATTERY_LIMITS, DEFAULT_BATTERY_LIMIT, Settings};
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

const TICK: Duration = Duration::from_secs(5);
const ICON_SIZE: u32 = 44;

enum UiEvent {
    Menu(MenuEvent),
    View {
        view: View,
        /// 도우미가 응답하는지.
        helper_ok: bool,
    },
    /// 도우미 설치 창이 닫혔다.
    InstallDone,
    /// 작업 스레드가 설정을 되돌리고 끝났다.
    Stopped,
}

enum WorkerCommand {
    Apply(Settings),
    Quit,
}

pub fn run() -> Result<(), Box<dyn Error>> {
    let home = PathBuf::from(std::env::var_os("HOME").ok_or("HOME을 알 수 없습니다")?);
    let support = home.join("Library/Application Support/dontsleep");
    std::fs::create_dir_all(&support)?;
    let Some(_lock) = lock(&support.join("lock"))? else {
        eprintln!("dontsleep이 이미 실행 중입니다");
        return Ok(());
    };
    let state = support.join("state.json");
    let agents = home.join("Library/LaunchAgents");
    let exe = std::env::current_exe()?;
    let mut current = settings::load(&state);

    let mut event_loop = EventLoopBuilder::<UiEvent>::with_user_event().build();
    event_loop.set_activation_policy(ActivationPolicy::Accessory); // Dock에 보이지 않게

    let proxy = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(Arc::new(move |e| {
        let _ = proxy.send_event(UiEvent::Menu(e));
    })));

    // 앱을 옮겼을 수 있으니 자동 실행 경로를 지금 위치로 맞춘다.
    if login::is_enabled(&agents) {
        login::set_enabled(&agents, &exe, true)?;
    }

    let install_proxy = event_loop.create_proxy();
    let (commands, inbox) = mpsc::channel();
    let proxy = event_loop.create_proxy();
    thread::spawn(move || work(current, inbox, proxy));

    let activity = activity::prevent_app_nap();
    let mut ui: Option<Ui> = None;
    event_loop.run(move |event, _, flow| {
        let _ = (&_lock, &activity); // 앱이 끝날 때까지 쥔다
        *flow = ControlFlow::Wait;
        match event {
            Event::NewEvents(StartCause::Init) => {
                match Ui::new(current, login::is_enabled(&agents)) {
                    Ok(built) => ui = Some(built),
                    Err(e) => {
                        eprintln!("dontsleep: 아이콘을 만들 수 없음: {e}");
                        *flow = ControlFlow::ExitWithCode(1);
                    }
                }
            }
            Event::UserEvent(UiEvent::View { view, helper_ok }) => {
                if let Some(ui) = &mut ui {
                    ui.show_helper(helper_ok);
                    ui.show(view);
                }
            }
            Event::UserEvent(UiEvent::InstallDone) => {
                if let Some(ui) = &mut ui {
                    ui.installing = false;
                }
                let _ = commands.send(WorkerCommand::Apply(current)); // 바로 다시 확인한다
            }
            Event::UserEvent(UiEvent::Stopped) => *flow = ControlFlow::Exit,
            Event::UserEvent(UiEvent::Menu(e)) => {
                let Some(ui) = &mut ui else { return };
                let limit = ui
                    .limits
                    .iter()
                    .find(|(_, item)| e.id == item.id())
                    .map(|(percent, _)| *percent);
                if e.id == ui.toggle.id() || limit.is_some() {
                    match limit {
                        Some(percent) => current.min_battery = percent,
                        None => current.wanted = !current.wanted,
                    }
                    ui.show_settings(current);
                    if let Err(e) = settings::save(&state, current) {
                        alert(format!("설정을 저장할 수 없습니다: {e}"));
                    }
                    let _ = commands.send(WorkerCommand::Apply(current));
                    // 도우미 없이는 켤 수 없으니 바로 설치로 잇는다.
                    if limit.is_none() && current.wanted && !ui.helper_ok {
                        ui.start_install(&exe, &install_proxy);
                    }
                } else if e.id == ui.login.id() {
                    if let Err(e) = login::set_enabled(&agents, &exe, !login::is_enabled(&agents)) {
                        alert(format!("자동 실행을 바꿀 수 없습니다: {e}"));
                    }
                    ui.login.set_checked(login::is_enabled(&agents));
                } else if e.id == ui.install.id() {
                    ui.start_install(&exe, &install_proxy);
                } else if e.id == ui.quit.id() && commands.send(WorkerCommand::Quit).is_err() {
                    *flow = ControlFlow::Exit;
                }
            }
            _ => {}
        }
    })
}

/// 이미 다른 앱이 쥐고 있으면 `None`.
fn lock(path: &Path) -> io::Result<Option<File>> {
    let file = File::create(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

fn work(mut settings: Settings, inbox: Receiver<WorkerCommand>, ui: EventLoopProxy<UiEvent>) {
    let mut controller = Controller::new();
    let mut mac = Mac;
    loop {
        let view = controller.tick(settings, &mut mac);
        let helper_ok = client::send(Path::new(SOCKET), Request::Status).is_ok();
        let _ = ui.send_event(UiEvent::View { view, helper_ok });
        match inbox.recv_timeout(TICK) {
            Ok(WorkerCommand::Apply(new)) => settings = new,
            Err(RecvTimeoutError::Timeout) => {}
            Ok(WorkerCommand::Quit) | Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    controller.shutdown(&mut mac);
    let _ = ui.send_event(UiEvent::Stopped);
}

struct Mac;

impl Device for Mac {
    fn read(&mut self) -> io::Result<Reading> {
        sensors::read()
    }

    fn send(&mut self, req: Request) -> io::Result<Response> {
        client::send(Path::new(SOCKET), req)
    }

    fn display_off(&mut self) {
        if sensors::has_external_display() {
            return; // 외부 모니터로 작업 중일 수 있다
        }
        // 멈춰도 상태 확인이 막히지 않게 따로 돌린다.
        thread::spawn(|| {
            let result = Command::new("/usr/bin/pmset")
                .arg("displaysleepnow")
                .status();
            if let Err(e) = result {
                eprintln!("dontsleep: 화면을 끌 수 없음: {e}");
            }
        });
    }
}

struct Ui {
    tray: TrayIcon,
    toggle: MenuItem,
    status: MenuItem,
    /// 배터리 한도(%)와 그 메뉴 항목.
    limits: Vec<(u8, CheckMenuItem)>,
    install: MenuItem,
    /// 설치 창이 떠 있는 동안에는 메뉴 항목을 막아 둔다.
    installing: bool,
    helper_ok: bool,
    login: CheckMenuItem,
    quit: MenuItem,
    shown: View,
}

impl Ui {
    fn new(settings: Settings, login_on: bool) -> Result<Self, Box<dyn Error>> {
        let shown = View::off("확인 중…");
        let toggle = MenuItem::new("", true, None);
        let status = MenuItem::new(&shown.status, false, None);
        let limits: Vec<_> = BATTERY_LIMITS
            .into_iter()
            .rev()
            .map(|percent| {
                (
                    percent,
                    CheckMenuItem::new(limit_text(percent), true, false, None),
                )
            })
            .collect();
        let limit_menu = Submenu::new("배터리 사용 시 유지 한도", true);
        for (_, item) in &limits {
            limit_menu.append(item)?;
        }
        let install = MenuItem::new("도우미 확인 중…", false, None);
        let login = CheckMenuItem::new("로그인 시 자동 실행", true, login_on, None);
        let quit = MenuItem::new("종료", true, None);
        let menu = Menu::new();
        menu.append_items(&[
            &status,
            &toggle,
            &PredefinedMenuItem::separator(),
            &limit_menu,
            &install,
            &login,
            &PredefinedMenuItem::separator(),
            &quit,
        ])?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_icon_templated(shell_icon(false)?) // 밝은/어두운 메뉴 막대에 맞춰 색이 바뀐다
            .with_tooltip(tooltip(&shown))
            .build()?;
        let ui = Self {
            tray,
            toggle,
            status,
            limits,
            install,
            installing: false,
            helper_ok: true,
            login,
            quit,
            shown,
        };
        ui.show_settings(settings);
        Ok(ui)
    }

    fn show_settings(&self, settings: Settings) {
        self.toggle.set_text(toggle_text(settings.wanted));
        for (percent, item) in &self.limits {
            item.set_checked(*percent == settings.min_battery);
        }
    }

    fn start_install(&mut self, exe: &Path, done: &EventLoopProxy<UiEvent>) {
        if self.installing {
            return;
        }
        self.installing = true;
        self.install.set_enabled(false);
        let (exe, done) = (exe.to_path_buf(), done.clone());
        thread::spawn(move || {
            if let Err(e) = installer::install(&exe) {
                alert(format!("도우미를 설치할 수 없습니다: {e}"));
            }
            let _ = done.send_event(UiEvent::InstallDone);
        });
    }

    fn show_helper(&mut self, ok: bool) {
        self.helper_ok = ok;
        if self.installing {
            return;
        }
        self.install.set_enabled(!ok);
        self.install
            .set_text(match (ok, installer::is_installed()) {
                (true, _) => "도우미 설치됨",
                (false, true) => "도우미 다시 설치…",
                (false, false) => "도우미 설치…",
            });
    }

    fn show(&mut self, mut view: View) {
        if view == self.shown {
            return;
        }
        if view.active != self.shown.active {
            let result = shell_icon(view.active)
                .and_then(|icon| Ok(self.tray.set_icon_templated(Some(icon))?));
            if let Err(e) = result {
                eprintln!("dontsleep: 아이콘을 바꿀 수 없음: {e}");
                view.active = self.shown.active; // 다음 확인 때 다시 바꾼다
            }
        }
        self.status.set_text(&view.status);
        let _ = self.tray.set_tooltip(Some(tooltip(&view)));
        self.shown = view;
    }
}

/// 메뉴를 막지 않고 알림 창을 띄운다.
fn alert(message: String) {
    eprintln!("dontsleep: {message}");
    thread::spawn(move || {
        let _ = Command::new("/usr/bin/osascript")
            .args(["-e", "on run argv", "-e"])
            .arg("display alert \"dontsleep\" message (item 1 of argv)")
            .args(["-e", "end run"])
            .arg(message)
            .output();
    });
}

fn toggle_text(wanted: bool) -> &'static str {
    if wanted { "끄기" } else { "켜기" }
}

fn limit_text(percent: u8) -> String {
    let default = if percent == DEFAULT_BATTERY_LIMIT {
        " (기본)"
    } else {
        ""
    };
    format!("{percent}%까지{default}")
}

fn tooltip(view: &View) -> String {
    format!("dontsleep: {}", view.status)
}

fn shell_icon(filled: bool) -> Result<Icon, Box<dyn Error>> {
    Ok(Icon::from_rgba(
        icon::shell(filled, ICON_SIZE),
        ICON_SIZE,
        ICON_SIZE,
    )?)
}
