# zen-herdr

<p align="center">
  <img src="assets/logo.png" alt="herdr" width="100" />
</p>

<p align="center">
  <strong>TUI Zen Mode & High-Contrast Status Visibility Edition of <a href="https://github.com/herdrdev/herdr">herdr</a></strong>
</p>

<p align="center">
  <a href="#빠른-시작-quick-start">빠른 시작</a> · <a href="#주요-기능-key-features">주요 기능</a> · <a href="#단축키-가이드-keyboard-shortcuts">단축키</a> · <a href="#설정-configuration">설정</a> · <a href="https://github.com/remiano-kim/zen-herdr/releases">Releases (다운로드)</a>
</p>

---

**`zen-herdr`** 는 코딩 에이전트(Claude Code, Codex, Gemini, OpenCode, Cursor 등)를 위한 터미널 멀티플렉서 런타임인 [`herdr`](https://github.com/herdrdev/herdr)에 **확장형 Zen Mode(결재·보류·브리핑·작업 배정 워크플로)** 와 **고대비 상태 시인성(Status Visibility)** 기능을 통합한 에디션입니다.

여러 개의 에이전트를 동시에 띄워 놓았을 때 어느 창이 멈췄는지(`Blocked`), 어느 창이 완료되었는지(`Done`) 일일이 찾아다닐 필요 없이, **한 화면에서 카드 결재하듯 에이전트를 순서대로 처리하고 놀고 있는 에이전트에 즉시 새 임무를 배정**할 수 있습니다.

---

## 빠른 시작 (Quick Start)

### 1. 실행 파일(`herdr.exe`)로 바로 실행 (Windows 64-bit)
별도의 Rust나 Zig 설치 없이, [**Releases 페이지**](https://github.com/remiano-kim/zen-herdr/releases)에서 **`herdr.exe`** (또는 `herdr-windows-x86_64.zip`) 파일 하나만 다운로드하여 실행하면 바로 동작합니다.

```powershell
.\herdr.exe
```

### 2. 핵심 단축키 한눈에 보기
| 기능 | 1단계 Direct 단축키 | 2단계 Prefix 단축키 (`Ctrl+B` 후) | 마우스 조작 |
| :--- | :--- | :--- | :--- |
| **Zen Mode 켜기 / 끄기** | **`Alt + z`** | `Ctrl+B` → `Shift+Z` | 상단 탭 바 우측 상태 요약 캡슐 클릭 또는 `[Exit Zen]` 클릭 |
| **결재 완료 후 다음 카드 (`Clear & Next`)** | **`Alt + a`** 또는 **`Alt + c`** | `Ctrl+B` → `Enter` | Zen 상단 `[✓ Clear & Next]` 클릭 |
| **현재 카드 보류 후 다음으로 (`Skip`)** | **`Alt + n`** | `Ctrl+B` → `]` | Zen 상단 `[Skip ↷]` 또는 `[Next Idle ↷]` 클릭 |
| **Inbox ↔ Dispatch 화면 전환** | **`Alt + d`** | `Ctrl+B` → `d` | Zen 상단 `[Inbox]` / `[Dispatch]` 탭 클릭 |

> **참고**: Windows 기본 터미널(Windows Terminal)에서 `Alt + Enter`는 창 전체화면 전환 단축키로 예약되어 있으므로, Windows에서는 **`Alt + a` (Approve)** 또는 **`Alt + c` (Clear)** 를 사용하면 창 크기 변화 없이 즉시 한 번에 결재됩니다.

---

## 주요 기능 (Key Features)

### 1. 확장형 Zen Mode 워크플로 (`Alt + z`)

Zen Mode를 켜면 좌측 사이드바와 일반 탭 바가 숨겨지고, **3줄짜리 Zen 전용 헤더 + 현재 집중해야 할 단일 에이전트 풀스크린 화면**으로 전환됩니다.

#### ① Inbox 큐 & Sticky Lock (화면 튐 방지)
- 전체 워크스페이스/탭의 에이전트 중 사용자의 개입이 필요한 에이전트를 **`Blocked`(입력/승인 대기, 최우선) → `Done`(미확인 작업 완료)** 순서로 정렬하여 가장 급한 **1장(Top of Stack)** 만 화면에 띄웁니다.
- **Sticky Lock**: 현재 에이전트 터미널을 보고 타이핑하는 도중에 백그라운드의 다른 에이전트가 `Blocked`나 `Done` 상태로 바뀌더라도 **현재 보고 있는 화면을 절대 강제로 빼앗지 않습니다.** 상단 대기열 카운터(`+N more`)만 조용히 갱신됩니다.

#### ② 명시적 결재(`Clear & Next`) & 보류(`Skip`)
- **자동 `seen` 보류**: 일반 모드에서는 완료된(`Done`) 패인을 화면에 비추면 즉시 확인(`seen`) 처리되지만, Zen Mode에서는 사용자가 결과를 충분히 검토할 수 있도록 **`Alt + a`(`Clear & Next`)를 누르거나 새 프롬프트를 입력해 에이전트가 `Working`으로 바뀔 때까지 카드를 유지**합니다.
- **보류(`Alt + n`, Skip)**: 지금 당장 결정하기 어려운 에이전트는 `Alt + n`을 눌러 **대기열 맨 뒤로 돌려보내고(Round-Robin)** 다음 에이전트부터 먼저 처리할 수 있습니다. 처리가 끝난 뒤 다시 돌아옵니다.

#### ③ All Clear 브리핑 보드 & Working 에이전트 Peek(엿보기)
- 처리할 `Blocked` 및 `Done` 에이전트가 모두 **0개**가 되면 터미널 화면 대신 중앙에 **`✓ ALL CLEAR — Time to chill`** 브리핑 보드가 표시됩니다.
- 이번 세션에서 결재 완료한 작업 수(`Cleared this session`)와 함께 현재 백그라운드에서 열심히 일하고 있는 **`Working` 에이전트 목록**을 실시간으로 보여줍니다.
- 목록에서 `↑`/`↓` 방향키로 에이전트를 선택해 **`Enter`** 를 누르거나 **마우스로 클릭**하면 해당 에이전트의 라이브 터미널을 즉시 **Peek(엿보기)** 할 수 있으며, 상단 `[← Back to All Clear]` 버튼으로 언제든 돌아올 수 있습니다.

#### ④ Worker Dispatch 모드 (`Alt + d` — 유휴 에이전트 작업 배정)
- 결재를 모두 마쳤거나 놀고 있는(`Idle`) 에이전트에 새 작업을 지시하고 싶을 때 **`Alt + d`** 를 누르면 **`Dispatch` 모드**로 전환됩니다.
- **MRU(최근 결재 우선) 정렬**: 방금 Zen Mode에서 결재를 마친 에이전트가 덱의 맨 위에 올라와 문맥을 이어서 작업 지시하기 편합니다.
- 유휴 에이전트를 선택(`Enter`, 숫자키 `1~9`, 또는 마우스 클릭)하면 해당 에이전트의 터미널이 즉시 연결됩니다.
- 터미널에 프롬프트를 입력하고 엔터를 쳐서 **에이전트 상태가 `Working`으로 바뀌는 순간, 자동으로 `Inbox` 모드로 복귀**합니다.

---

### 2. 상태 시인성(Status Visibility) 강화

Zen Mode를 켜지 않은 일반 멀티 패인/탭 화면에서도 에이전트 상태를 한눈에 파악할 수 있도록 3가지 시각적 장치가 추가되었습니다.

#### ① 상단 탭 바 상태 아이콘 & 우측 전역 상태 요약 캡슐
- **개별 탭 상태 표시**: 각 탭 안에 속한 에이전트의 최고 우선순위 상태(`×` Red / `✓` Teal / `◐`·`●` Green)가 탭 번호 옆에 직접 표시되며, 비활성 탭이라도 `Blocked`나 `Done` 상태면 굵은 글씨(Bold)로 강조됩니다.
- **우측 전역 상태 요약 캡슐**: 탭 바 우측 끝에 전체 에이전트 현황이 **` × 1 blocked ` ` ✓ 2 done ` ` ◐ 3 working `** 형태의 고대비 캡슐로 상시 표시됩니다. **이 캡슐을 마우스로 클릭하면 즉시 Zen Mode로 진입**합니다.

#### ② 사이드바 `Pills` 고대비 배지 스타일
- 기존 `dots`(`●`/`○`), `symbols`(`×`/`◐`/`✓`/`○`) 외에 세 번째 상태 표시 스타일인 **`pills`** 가 추가되었습니다.
- 활성화 방법:
  - 좌측 사이드바 하단 **`menu` → `Settings` → `Indicators`** 에서 **`Pills`** 클릭
  - 또는 `config.toml`에 `status_indicators = "pills"` 설정
- `Pills` 모드에서는 `Blocked`가 **붉은 배경 알약 배지(` × ` / ` BLOCKED `)** 로, `Done`이 **청록 배경 알약 배지(` ✓ ` / ` DONE `)** 로 렌더링되어 멀리서도 즉시 식별됩니다.

#### ③ 분할 패인(Split Pane) 테두리 색상 강조 & 상단 타이틀 배지
- 한 탭 안에 여러 패인을 분할(Split)해 놓았을 때, 포커스되지 않은 패인이라도:
  - **`Blocked` 상태**이면 패인 테두리 전체가 **붉은색(`Red`)** 으로 강조되고 상단 타이틀에 **` × BLOCKED `** 배지가 붙습니다.
  - **미확인 완료(`Done`) 상태**이면 패인 테두리 전체가 **청록색(`Teal`)** 으로 강조되고 상단 타이틀에 **` ✓ DONE `** 배지가 붙습니다.
  - **`Working` 상태**이면 상단 타이틀에 **` ◐ working `** 표시가 붙습니다.

---

## 단축키 가이드 (Keyboard Shortcuts)

### Zen Mode 전용 단축키
- **`Alt + z`** (`Ctrl+B` → `Shift+Z`): Zen Mode 진입 / 종료 토글
- **`Alt + a`** 또는 **`Alt + c`** (`Ctrl+B` → `Enter`):
  - `Inbox`에서: 현재 에이전트 확인 완료(`seen`) 처리 및 다음 카드로 이동
  - `All Clear` / `Dispatch` 목록에서: 현재 선택된 항목 열기(Peek / 작업 배정)
- **`Alt + n`** (`Ctrl+B` → `]`):
  - `Inbox`에서: 현재 카드를 대기열 맨 뒤로 보류(Skip)하고 다음 카드로 이동
  - `Dispatch` 터미널에서: 다음 유휴(`Idle`) 에이전트 터미널로 순환(`Next Idle ↷`)
- **`Alt + d`** (`Ctrl+B` → `d`): Zen `Inbox` 탭 ↔ `Worker Dispatch` 탭 전환
- **브리핑 / Dispatch 보드 내 탐색**:
  - `↑` / `↓` (또는 `j` / `k`): 에이전트 목록 이동
  - `1` ~ `9`: 해당 번호의 에이전트 즉시 선택
  - `Enter`: 선택한 에이전트 터미널 열기
  - `g`: 새 Git Worktree 워크스페이스 생성 모달 열기
  - `Esc`: Zen Mode 종료

### 기본 `herdr` 주요 단축키 (`Prefix` = `Ctrl+B`)
- `Ctrl+B` → `c`: 새 탭 생성
- `Ctrl+B` → `v` / `-`: 수직 / 수평 패인 분할
- `Ctrl+B` → `h` / `j` / `k` / `l`: 패인 간 포커스 이동
- `Ctrl+B` → `z`: 현재 패인 줌(Zoom) 토글
- `Ctrl+B` → `w`: 워크스페이스 네비게이션 모드
- `Ctrl+B` → `Shift+N`: 새 워크스페이스 생성
- `Ctrl+B` → `Shift+G`: 새 Git Worktree 생성
- `Ctrl+B` → `s`: Settings(설정) 오버레이 열기
- `Ctrl+B` → `?`: 전체 단축키 도움말 열기
- `Ctrl+B` → `q`: 세션 유지한 채 클라이언트 종료(Detach)

---

## 설정 (Configuration)

설정 파일(`~/.config/herdr/config.toml` 또는 Windows의 `%APPDATA%\herdr\config.toml`)에서 고대비 `pills` 배지와 Zen Mode 단축키를 자유롭게 커스터마이징할 수 있습니다.

```toml
[ui]
# 상태 표시 스타일: "dots" | "symbols" | "pills"
status_indicators = "pills"
# 분할 패인 상단 테두리에 에이전트 이름 표시
show_agent_labels_on_pane_borders = true

[keys]
prefix = "ctrl+b"
toggle_zen = ["prefix+shift+z", "alt+z"]
zen_ack_next = ["prefix+enter", "alt+a", "alt+c", "alt+enter"]
zen_skip = ["prefix+]", "alt+n"]
zen_toggle_dispatch = ["prefix+d", "alt+d"]
```

---

## 소스에서 빌드하기 (Building from Source)

1. **사전 요구사항**:
   - Rust (`stable` 툴체인)
   - [Zig 0.16.0](https://ziglang.org/download/) (`vendor/libghostty-vt` 컴파일용)
2. **빌드 명령어**:
   ```powershell
   git clone https://github.com/remiano-kim/zen-herdr.git
   cd zen-herdr

   # Zig 0.16.0 경로가 PATH에 없는 경우 지정
   # $env:ZIG = "C:\path\to\zig-0.16.0\zig.exe"

   cargo +stable build --release
   .\target\release\herdr.exe
   ```

---

## License

Based on [herdr](https://github.com/herdrdev/herdr), licensed under the [Apache License 2.0](LICENSE).
