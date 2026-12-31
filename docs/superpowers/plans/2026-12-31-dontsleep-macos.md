# dontsleep macOS Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 덮개를 닫아도 맥이 잠들지 않게 하는 메뉴 막대 앱을 만든다.

**Architecture:** 일반 권한 앱이 덮개, 전원, 온도를 5초마다 읽고 순수 규칙(`policy`)으로 유지 여부를 정한다. root 도우미는 Unix 소켓으로 정해진 명령만 받아 `pmset`을 실행한다. `HOLD`는 30초짜리 임대이며, 앱이 갱신하지 않으면 도우미가 원래 값으로 되돌린다.

**Tech Stack:** Rust 2024 edition, `tao` + `tray-icon`(메뉴 막대), `tiny-skia`(아이콘), `core-foundation` + IOKit FFI(상태 읽기), `objc2-foundation`(온도), `serde_json`(설정), `libc`, launchd.

**Spec:** `docs/superpowers/specs/2026-12-31-dontsleep-design.md`

윈도우 버전은 맥 실사용 시험 뒤 별도 계획으로 쓴다. `policy`와 `icon`은 그때 그대로 쓰므로 OS 코드를 넣지 않는다.

## Global Constraints

- 전원이 빠지고 덮개가 닫힌 뒤 유예 시간: 10분
- 앱은 `HOLD`를 10초마다 보내고, 도우미는 30초 동안 못 받으면 복원한다.
- 아이콘은 실제 `SleepDisabled` 값을 다시 읽어 확인한 뒤에만 채운다.
- 도우미는 `HOLD`, `RELEASE`, `SLEEP`, `STATUS`만 처리하고 받은 문자열을 셸에 넘기지 않는다. `/usr/bin/pmset`은 절대 경로와 고정 인자로만 실행한다.
- 도우미 소켓에는 설치한 사용자의 uid만 접속할 수 있다.
- 식별자: 앱 `com.dontsleep.app`, 도우미 `com.dontsleep.helper`
- 화면 잠금 설정은 건드리지 않는다. 사용자에게 보이는 문구는 한국어다.

## Review Focus

1. 앱이 강제 종료됨: 30초 안에 원래 설정으로 돌아와야 한다. (Task 3)
2. 도우미가 강제 종료되거나 맥이 재부팅됨: 도우미가 다시 뜰 때 남은 설정을 되돌려야 한다. (Task 3)
3. 켜기 전부터 `SleepDisabled`가 켜져 있었음: 끌 때 0이 아니라 원래 값으로 돌아가야 한다. (Task 3)
4. 전원이 10분 안에 여러 번 빠졌다 꽂힘: 매번 10분을 새로 세야 한다. (Task 2)
5. 도우미가 없거나 응답하지 않음: 앱이 멈추지 않고 꺼짐 아이콘과 이유를 보여야 한다. (Task 4, 5)

## 파일 구조

| 파일 | 책임 |
|---|---|
| `src/lib.rs` | 모듈 선언 |
| `src/policy.rs` | 유지/해제 규칙 (OS 코드 없음) |
| `src/icon.rs` | 조개 아이콘 그리기 (OS 코드 없음) |
| `src/protocol.rs` | 도우미 명령과 응답 |
| `src/lease.rs` | 임대, 원래 값 저장과 복원 |
| `src/macos/sensors.rs` | 덮개, 전원, 온도, `SleepDisabled` 읽기 |
| `src/macos/client.rs` | 도우미 소켓 클라이언트 |
| `src/macos/login.rs` | 로그인 시 자동 실행 |
| `src/settings.rs` | 마지막 켜짐 선택 저장 |
| `src/bin/dontsleep-helper.rs` | root 도우미 |
| `src/main.rs` | 메뉴 막대 앱 |
| `packaging/`, `scripts/` | plist, 빌드, 설치, 제거 |

---

### Task 1: 덮개 실험 (통과해야 다음으로 진행)

**Files:** 이미 작성됨: `scripts/lid-test.sh`

- [ ] **Step 1: 비교 시험.** Caffeine 등 잠자기 방지 앱을 끄고 전원을 뺀 뒤 `sudo bash scripts/lid-test.sh 3 --control`을 실행하고 덮개를 닫는다. 예상: `결과: 잠들었음`. 깨어 있었다면 다른 원인이 맥을 깨워 두는 것이므로 먼저 찾는다.
- [ ] **Step 2: 전원 연결 시험.** `sudo bash scripts/lid-test.sh 10`. 통과: `결과: 깨어 있었음`
- [ ] **Step 3: 배터리 시험.** 전원을 빼고 같은 명령을 실행한다. 통과: `결과: 깨어 있었음`
- [ ] **Step 4: 판정.** Step 2가 실패하면 여기서 멈추고 설계를 다시 정한다. Step 3만 실패하면 배터리 10분 유예를 뺄지 사용자에게 묻는다. 결과를 설계 문서의 "제약과 확인된 사실"에 적는다.

### Task 2: 프로젝트와 유지 규칙

**Files:** Create: `Cargo.toml`, `.gitignore`(`/target`, `lid-test-*.csv`), `src/lib.rs`, `src/policy.rs`(테스트 포함)

**Interfaces — Produces:**

```rust
pub const GRACE: Duration = Duration::from_secs(600);
pub enum Thermal { Ok, Serious, Critical }
pub struct Inputs { pub wanted: bool, pub lid_closed: bool, pub on_ac: bool, pub thermal: Thermal }
pub enum Decision { Hold, Release, ReleaseAndSleep }
impl Policy {
    pub fn new() -> Self;
    pub fn step(&mut self, input: Inputs, now: Instant) -> Decision;
    pub fn grace_left(&self, now: Instant) -> Option<Duration>; // 메뉴 표시용
}
```

- [ ] **Step 1: 환경 준비.** `rustup default stable` 후 `cargo --version`이 동작해야 한다(Homebrew rustup은 `$(brew --prefix rustup)/bin`을 PATH에 추가). `git init`, `cargo init --name dontsleep`
- [ ] **Step 2: 실패하는 테스트 작성.** 도우미 `inp(wanted, lid_closed, on_ac)`는 `Thermal::Ok`를 쓴다. `t(s)`는 시작 시각에 `s`초를 더한 값이다.

| 테스트 | 순서와 기대값 |
|---|---|
| `off_releases` | 꺼짐 → `Release` |
| `on_ac_lid_closed_holds` | 켜짐, 닫힘, 전원: t(0), t(100000) 모두 `Hold` |
| `battery_lid_open_holds` | 켜짐, 열림, 배터리: t(0), t(100000) 모두 `Hold` |
| `battery_lid_closed_sleeps_after_grace` | t(0) `Hold`, t(599) `Hold`, t(600) `ReleaseAndSleep`, t(605) `Release` |
| `grace_restarts_after_ac_returns` | 배터리 t(0), 전원 t(500), 배터리 t(505), t(1104) `Hold`, t(1105) `ReleaseAndSleep` |
| `opening_lid_cancels_grace` | 배터리 닫힘 t(0), 열림 t(500), 닫힘 t(505), t(1104) `Hold` |
| `ac_return_after_expiry_holds_again` | 만료 뒤 전원 연결 → `Hold` |
| `critical_heat_releases_now` | 닫힘, 전원, `Critical` → `ReleaseAndSleep`, 다음은 `Release`. 열림이면 `Release` |
| `heat_latches_until_ok` | `Critical` 뒤 `Serious` → `Release`, `Ok` → `Hold` |
| `serious_heat_alone_holds` | 처음부터 `Serious` → `Hold` |

- [ ] **Step 3:** `cargo test policy` → 컴파일 실패 확인
- [ ] **Step 4:** `src/policy.rs` 구현. 상태는 `battery_since: Option<Instant>`, `hot: bool`, `slept: bool` 셋이다. `slept`는 `Hold`를 돌려줄 때 지운다.
- [ ] **Step 5:** `cargo test policy` → 10개 통과
- [ ] **Step 6:** 커밋 `feat: add keep-awake policy`

### Task 3: root 도우미

**Files:** Create: `src/protocol.rs`, `src/lease.rs`, `src/bin/dontsleep-helper.rs`

**Interfaces — Produces:**

```rust
// protocol.rs — 한 연결에 한 줄 요청, 한 줄 응답
pub const SOCKET: &str = "/var/run/dontsleep.sock";
pub enum Request { Hold, Release, Sleep, Status }   // "HOLD\n" 등
pub enum Response { Held, Released, Err(String) }    // "OK held\n", "OK released\n", "ERR <이유>\n"
// 둘 다 fn parse(&str) -> Option<Self>, fn to_line(&self) -> String

// lease.rs
pub const LEASE: Duration = Duration::from_secs(30);
pub trait Power {
    fn sleep_disabled(&self) -> io::Result<bool>;
    fn set_sleep_disabled(&mut self, on: bool) -> io::Result<()>;
    fn sleep_now(&mut self) -> io::Result<()>;
}
impl<P: Power> Lease<P> {
    pub fn open(power: P, marker: PathBuf) -> io::Result<Self>; // 표시 파일이 남아 있으면 복원
    pub fn handle(&mut self, req: Request, now: Instant) -> Response;
    pub fn tick(&mut self, now: Instant) -> io::Result<()>;     // 만료되면 복원
    pub fn restore(&mut self) -> io::Result<()>;
}
```

- [ ] **Step 1: 실패하는 테스트 작성.** 가짜 `Power`와 임시 폴더를 쓴다.
  - `parse_rejects_unknown`: `"HOLD; rm"`, `"hold"`, `""` → `None`
  - `hold_sets_and_reports_held`: `Hold` → `Held`, 값 true, 표시 파일 내용 `0`
  - `hold_reports_err_when_not_applied`: 설정해도 값이 false로 남는 가짜 → `Err`, 표시 파일 없음
  - `expires_after_30s_without_heartbeat`: t(0) `Hold`, t(29) `tick` 후 true, t(30) `tick` 후 false
  - `heartbeat_extends`: t(0), t(20) `Hold`, t(49) true, t(50) false
  - `startup_restores_leftover_marker`: 값 true, 표시 파일 `0`으로 `open` → 값 false, 표시 파일 없음
  - `restores_preexisting_true`: 원래 true에서 `Hold`, `Release` → 여전히 true
  - `sleep_restores_then_sleeps`: 복원이 `sleep_now`보다 먼저 호출됨
- [ ] **Step 2:** `cargo test` → 새 테스트 실패 확인
- [ ] **Step 3: `protocol.rs`와 `lease.rs` 구현.** 표시 파일은 설정을 바꾸기 **전에** 쓰고, 복원에 성공한 뒤 지운다.
- [ ] **Step 4: 도우미 실행 파일 구현.** 인자는 `--uid <숫자>`다.
  - 표시 파일은 `/var/db/dontsleep/held`에 둔다.
  - 실제 `Power`는 `pmset -a disablesleep 0|1`, `pmset sleepnow`를 쓰고, 읽기는 `IOPMrootDomain`의 `SleepDisabled`를 쓴다.
  - 소켓은 해당 uid 소유, 권한 0600이며 연결마다 `getpeereid`로 다시 확인한다.
  - 요청은 64바이트까지, 읽기 제한 시간은 2초다. 연결 대기 중에도 1초마다 `tick`을 부른다.
  - `SIGTERM`과 `SIGINT`를 받으면 복원한 뒤 끝낸다.
- [ ] **Step 5:** `cargo test && cargo build` → 모두 통과
- [ ] **Step 6:** 커밋 `feat: add privileged helper with lease`

### Task 4: 센서와 클라이언트

**Files:** Create: `src/macos/mod.rs`, `src/macos/sensors.rs`, `src/macos/client.rs`, `examples/sensors.rs`

**Interfaces — Consumes:** `policy::Thermal`, `protocol::{Request, Response}`. **Produces:**

```rust
pub struct Reading { pub lid_closed: bool, pub on_ac: bool, pub thermal: Thermal, pub sleep_disabled: bool }
pub fn read() -> io::Result<Reading>;
pub fn send(socket: &Path, req: Request) -> io::Result<Response>; // 연결, 읽기, 쓰기 제한 2초
```

- [ ] **Step 1: 실패하는 테스트 작성.** 임시 소켓 서버를 쓴다.
  - `send_round_trip`: `HOLD\n`을 받고 `OK held\n`을 보내면 `Response::Held`
  - `send_missing_socket_errors`: 없는 경로 → `Err`
  - `send_times_out`: 응답하지 않는 서버 → 3초 안에 `Err`
- [ ] **Step 2:** `cargo test client` → 실패 확인
- [ ] **Step 3: 구현.** 덮개는 `IOPMrootDomain`의 `AppleClamshellState`, 전원은 `IOPSGetProvidingPowerSourceType`, 온도는 `NSProcessInfo.thermalState`를 읽는다(Nominal, Fair → `Ok`). Task 3의 `SleepDisabled` 읽기도 이 코드를 같이 쓴다.
- [ ] **Step 4:** `cargo test client` → 3개 통과. `cargo run --example sensors`의 전원 값이 충전기를 뺐다 꽂을 때 바뀌는지 확인
- [ ] **Step 5:** 커밋 `feat: read macOS power state and talk to helper`

### Task 5: 메뉴 막대 앱

**Files:** Create: `src/icon.rs`, `src/settings.rs`, `src/macos/login.rs`, `src/main.rs`

**Interfaces — Produces:**

```rust
pub fn shell(filled: bool, size: u32) -> Vec<u8>;              // RGBA, 검정과 투명도만
pub fn load(path: &Path) -> bool;                              // 없거나 깨진 파일 → false
pub fn save(path: &Path, wanted: bool) -> io::Result<()>;
pub fn set_enabled(dir: &Path, exe: &Path, on: bool) -> io::Result<()>; // LaunchAgent plist 쓰기/삭제
pub fn is_enabled(dir: &Path) -> bool;
```

- [ ] **Step 1: 실패하는 테스트 작성**
  - `icon_size`: `shell(true, 44).len() == 44 * 44 * 4`
  - `filled_has_more_ink`: 채운 아이콘의 알파 합이 윤곽선의 2배보다 큼
  - `settings_round_trip`, `corrupt_settings_is_off`
  - `login_toggle`: 켜면 plist에 실행 파일 경로와 `RunAtLoad`가 있고, 끄면 파일이 없음. 경로의 `&`는 `&amp;`로 저장됨
- [ ] **Step 2:** `cargo test` → 새 테스트 실패 확인
- [ ] **Step 3: 네 모듈 구현.** 아이콘은 부채꼴 조개껍데기와 세로 골 3개다. 채운 모양에서는 골을 투명하게 뚫는다. 설정은 `~/Library/Application Support/dontsleep/state.json`에 `{"wanted":true}`로 저장한다.
- [ ] **Step 4: `main.rs` 구현**
  - Dock에 보이지 않게 하고(Accessory), 아이콘은 template 이미지로 써서 밝은/어두운 메뉴 막대에 맞춘다.
  - 파일 잠금으로 하나만 실행한다.
  - 소켓 통신은 작업 스레드에서 하고, 5초마다 `read()` → `Policy::step()`을 부른다. `Hold`면 10초마다 `HOLD`, `Release`로 바뀌면 `RELEASE`, `ReleaseAndSleep`이면 `SLEEP`을 보낸다.
  - `HOLD` 응답이 `Held`이고 `sleep_disabled`가 true일 때만 채운 아이콘을 쓴다.
  - 유지 중 덮개가 닫히는 순간 `/usr/bin/pmset displaysleepnow`를 한 번 실행한다.
  - 메뉴: `켜기`/`끄기`, 상태 한 줄, `로그인 시 자동 실행`(체크), `도우미 설치…`(연결 안 될 때만), `종료`
  - 상태 문구: `꺼짐`, `켜짐 - 덮개를 닫아도 됩니다`, `배터리 - N분 뒤 잠자기 허용`, `과열로 해제됨`, `도우미가 설치되지 않음`, `적용 실패: <이유>`
  - 종료할 때 `RELEASE`를 보내되 마지막 켜짐 선택은 저장해 둔다.
- [ ] **Step 5:** `cargo test` 통과. 도우미 없이 `cargo run` → 켜기를 눌러도 윤곽선 아이콘과 `도우미가 설치되지 않음`이 보이고 메뉴가 멈추지 않음
- [ ] **Step 6:** 커밋 `feat: add menu bar app`

### Task 6: 설치와 완전 제거

**Files:** Create: `packaging/Info.plist`(`LSUIElement` true), `packaging/com.dontsleep.helper.plist`(`RunAtLoad`, `KeepAlive`), `scripts/build-app.sh`, `scripts/install-helper.sh`, `scripts/uninstall.sh`, `README.md`

**Interfaces — Produces:** `install-helper.sh <uid> <helper 경로>`. 앱의 `도우미 설치…`는 앱 번들 안의 이 스크립트를 macOS 관리자 암호 창(`osascript`)으로 실행한다.

- [ ] **Step 1: 스크립트 작성**
  - `build-app.sh`: release 빌드로 `dist/dontsleep.app`을 만들고 ad-hoc 서명한다.
  - `install-helper.sh`: 도우미를 `/Library/PrivilegedHelperTools/com.dontsleep.helper`(root:wheel, 0755)에 복사하고, plist를 `/Library/LaunchDaemons/`(root:wheel, 0644)에 두고 `launchctl bootstrap system`을 실행한다. 다시 실행해도 안전하게 먼저 `bootout`한다. uid가 숫자가 아니면 거부한다.
  - `uninstall.sh`: 앱을 끝내고 도우미를 `bootout`(이때 복원됨)한 뒤 plist, 도우미, 표시 폴더, 소켓, 자동 실행 plist, 설정을 지운다. 마지막에 `SleepDisabled` 값을 출력한다.
- [ ] **Step 2:** `bash -n scripts/*.sh`, `plutil -lint packaging/*.plist` → 오류 없음
- [ ] **Step 3: 설치 시험.** 암호는 사용자가 입력한다. 설치 후 `켜기` → `ioreg -r -n IOPMrootDomain -d 1 | grep SleepDisabled`가 `Yes`, `끄기` → `No`
- [ ] **Step 4:** README에 설치, 사용, 제거, 수동 복구 명령(`sudo pmset -a disablesleep 0`), 외출 전 확인 목록(전원, Claude 원격 제어 실행, 자동 업데이트 재시작 끄기, FileVault SSH 해제)을 쓴다.
- [ ] **Step 5:** 커밋 `feat: add packaging and uninstall`

### Task 7: 맥 실사용 시험

- [ ] 전원 연결, 덮개 닫고 1시간 뒤 휴대폰으로 Claude에 명령을 보내 응답을 받는다.
- [ ] 덮개를 닫은 채 전원을 뺀다. 10분 뒤 잠들고, `pmset -g log`에 그 시각의 잠자기가 남는다.
- [ ] 5분 만에 전원을 다시 꽂으면 계속 깨어 있다.
- [ ] 잠든 뒤 덮개를 닫은 채 전원만 다시 꽂아 다시 켜지는지 본다. 잠든 맥에서는 앱이 돌지 않으므로 안 될 수 있다. 결과를 README에 적는다.
- [ ] 켜진 상태에서 `kill -9 <앱 pid>` → 30초 안에 `SleepDisabled`가 `No`
- [ ] 켜진 상태에서 `sudo kill -9 <도우미 pid>` → 도우미가 다시 뜨고, 앱의 다음 `HOLD`로 다시 `Yes`
- [ ] 켜진 상태에서 재부팅 → 로그인 전에 SSH로 확인할 수 있으면 `No`, 앱 실행 뒤 마지막 선택대로 적용
- [ ] `uninstall.sh` 실행 → 남은 파일이 없고 `SleepDisabled`가 `No`

---

## 진행 상황 (2026-12-31)

- 완료: Task 2, 4, 5. `protocol.rs`는 Task 4에서 만들었다.
- 대기: Task 1(덮개 실험). 통과해야 Task 3, 6, 7을 진행한다.

계획과 다르게 한 것:

- 명령과 상태 문구 판단은 `src/macos/controller.rs`에 두었다. 테스트하기 위해서다.
- `HOLD`는 10초가 아니라 5초마다 보낸다.
- `도우미 설치…` 메뉴는 Task 6에서 넣는다.
- 외부 모니터가 연결돼 있으면 덮개를 닫아도 화면을 끄지 않는다.
- App Nap을 막는다(`src/macos/activity.rs`). 덮개를 닫은 동안의 효과는 Task 7에서 확인한다.

검토에서 나왔고 Task 3에서 도우미와 함께 고칠 작은 문제:

- 상태 읽기가 실패하면 끄기를 눌러도 `RELEASE`를 보내지 않는다(30초 임대가 끝나면 풀린다).
- 응답을 멈춘 도우미가 약 15분 뒤 "설치되지 않음"으로 보인다. 그 전 문구에는 영어 오류가 섞인다.
- `pmset displaysleepnow`에 제한 시간이 없다.
- 아이콘 바꾸기가 실패하면 다시 시도하지 않는다.
- 설정 저장 실패를 화면에 알리지 않는다.
- 종료 신호(SIGTERM)를 받으면 `RELEASE` 없이 끝난다(임대에 맡긴다).
- 테스트의 가짜 맥이 읽기 실패와 `ERR` 응답을 흉내 내지 못한다.
