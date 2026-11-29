# TokenLab

[English](README.md) | [Tiếng Việt](README.vi.md)

![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)
![Version](https://img.shields.io/badge/version-1.0.8-informational.svg)
![Rust](https://img.shields.io/badge/built%20with-Rust-orange.svg)

**Công cụ theo dõi lượng token và chi phí ước tính của các AI coding agent trên máy bạn, ưu tiên chạy cục bộ.**

TokenLab là một file thực thi Rust duy nhất, kèm dashboard Astro nhúng sẵn. Nó đọc các log sử dụng mà các AI coding agent của bạn đã ghi ra đĩa, chuẩn hóa về một schema chung, ước tính chi phí từ bảng giá model, rồi phục vụ kết quả tại `http://127.0.0.1:3737`. Ngoài ra còn có CLI và HTTP API trả về JSON.

TokenLab không chèn vào tiến trình của agent và không gọi API thanh toán của nhà cung cấp. Nó chỉ đọc file cục bộ. Chi phí chỉ là ước tính, không phải hóa đơn.

## Mục lục

- [Tính năng](#tính-năng)
- [Bắt đầu nhanh](#bắt-đầu-nhanh)
- [Các agent được hỗ trợ](#các-agent-được-hỗ-trợ)
- [Cách ước tính chi phí](#cách-ước-tính-chi-phí)
- [Tham chiếu CLI](#tham-chiếu-cli)
- [Cấu hình](#cấu-hình)
- [Vị trí dữ liệu và quyền riêng tư](#vị-trí-dữ-liệu-và-quyền-riêng-tư)
- [Máy chủ MCP](#máy-chủ-mcp)
- [Mô hình bảo mật](#mô-hình-bảo-mật)
- [HTTP API](#http-api)
- [Dashboard](#dashboard)
- [Kiến trúc](#kiến-trúc)
- [Phát triển](#phát-triển)
- [Đóng góp](#đóng-góp)
- [Xử lý sự cố](#xử-lý-sự-cố)
- [Câu hỏi thường gặp](#câu-hỏi-thường-gặp)
- [Giấy phép](#giấy-phép)

## Tính năng

- Theo dõi token input, output, cache-read, cache-write theo từng request, kèm chi phí ước tính.
- Hỗ trợ 52 agent đã đăng ký (CLI lập trình, tiện ích IDE, và các gateway router/proxy). Xem [Các agent được hỗ trợ](#các-agent-được-hỗ-trợ).
- Phân tích theo agent, model, ngày và giờ, trong các khoảng Hôm nay, 24h, 7d, 30d và Toàn bộ.
- Giá: bảng giá tích hợp sẵn, danh mục model trực tuyến của OpenRouter, và giá tùy chỉnh của bạn.
- Dashboard (các trang Dashboard, Agents, Models, Settings) nhúng trong file thực thi. Cập nhật trực tiếp qua server-sent events.
- Lệnh CLI cho thống kê, chi phí, quét, phát hiện agent và sao lưu.
- Quét tăng dần: file không đổi được bỏ qua nhờ chỉ mục dấu vân tay theo từng file, và snapshot nhị phân giúp khởi động nhanh hơn.
- Sao lưu tùy chọn và gộp dữ liệu nhiều máy qua GitHub Gist của chính bạn.
- Tính năng riêng cho Windows: biểu tượng khay hệ thống, tự chạy khi đăng nhập kèm một scheduled task theo người dùng để khởi động lại server khi nó chết, và shortcut Desktop.
- Chạy trên Windows, macOS và Linux.

## Bắt đầu nhanh

Hiện chưa có bản build sẵn hay gói cho trình quản lý gói. Hãy build từ mã nguồn.

### Yêu cầu

- Rust (toolchain stable) và trình biên dịch C (SQLite được đóng gói và biên dịch từ mã nguồn).
- Node.js 22 trở lên và npm, để build giao diện web. CI dùng Node 22.

### Build và chạy

```bash
git clone https://github.com/quangminh1212/TokenLab.git
cd TokenLab/rust
cargo build --release        # đồng thời build UI Astro trong ../web và nhúng vào binary
./target/release/tokenlab serve --open
```

Trên Windows, file thực thi là `rust\target\release\tokenlab.exe`. Nếu trình duyệt không tự mở, hãy vào `http://127.0.0.1:3737`.

`rust/build.rs` chỉ build UI cho bản release. Bản debug, `cargo check` và `cargo test` không đụng tới Node. Nếu binary không có UI, nó chỉ phục vụ API. Xem [Phát triển](#phát-triển) để biết các biến điều khiển build.

### Script khởi chạy

`run.bat` (Windows) và `run.sh` (macOS/Linux) chạy `cargo run --release -- serve` và cần cài sẵn Rust. Nếu chưa có `web/dist`, script tự chạy `npm ci && npm run build` trước (cần Node 22).

### Chạy khi đăng nhập (Windows)

Autostart ghi lại đường dẫn của file thực thi. Khi bạn chạy binary từ thư mục `target` của cargo, `tokenlab setup` trước tiên cài một bản sao vào `%LOCALAPPDATA%\Programs\tokenlab\` và đăng ký bản đó, nên build lại không làm hỏng mục khởi động. Nếu dùng binary ở nơi khác, hãy giữ nó ở một đường dẫn cố định. Sau đó:

```bash
tokenlab setup
```

`setup` đăng ký tự chạy khi đăng nhập, tạo shortcut Desktop và khởi động dashboard nếu chưa chạy. Dùng `--no-autostart`, `--no-desktop` hoặc `--no-serve` để bỏ qua từng bước. Autostart chỉ được cài đặt trên Windows. Trên Linux và macOS, `setup` tạo launcher desktop theo kiểu best-effort (`tokenlab.desktop` hoặc file `.command`) nhưng không đăng ký mục khởi động cùng hệ thống.

### Xem nhanh bằng CLI

```bash
tokenlab doctors                          # agent nào được phát hiện
tokenlab stats --since 7d --by model      # token và chi phí
tokenlab cost                             # báo cáo chi phí (mặc định: 30 ngày gần nhất)
```

## Các agent được hỗ trợ

`tokenlab doctors` liệt kê mọi agent kèm trạng thái: `OK` (đã phát hiện và bật), `PATH` (đã phát hiện nhưng chưa bật) hoặc `--` (không phát hiện). Một agent bị bỏ qua khi quét nếu không có thư mục dữ liệu nào của nó tồn tại.

Các agent đã đăng ký (52):

| Nhóm | Agent |
|---|---|
| Agent có parser riêng | Claude Code, OpenAI Codex, Cursor, Windsurf, Grok (xAI), Gemini CLI, OpenCode, DeepSeek Harness (`dsh`), Hermes Agent, OpenClaw (cả clawdbot, moltbot, moldbot), Antigravity, Devin, QwenCoder Cloud |
| Gateway router và proxy | 9Router, RouterLab (id `routerlab`), LiteLLM |
| Parser JSONL chung | Aider, Amazon Q, Amp, Blackbox AI, Cline, CodeBuddy, Codebuff, CodeWhale, Command Code, Continue.dev, GitHub Copilot, Crush, Factory Droid, Forge, Gajae-Code, Goose, iFlow, Jcode, JetBrains Junie, Kilo Code, Kimi CLI, Kiro, MiMo Code, Mux, Ollama, Open Code Review, Pi / Oh My Pi, Qoder, Qwen CLI, Roo Code, Trae, Void, Warp AI, WorkBuddy, ZCode, Zed Agent |

Lưu ý về độ chính xác:

- **Claude Code** được đọc từ `<root>/projects/**/*.jsonl` và `<root>/transcripts/**/*.jsonl`, trong đó root là `$CLAUDE_CONFIG_DIR`, từng mục của `$CLAUDE_CONFIG_DIRS`, `~/.claude` hoặc `~/.config/claude`.
- **Codex** được đọc từ các file rollout JSONL và cơ sở dữ liệu SQLite trạng thái trong `$CODEX_HOME` hoặc `~/.codex`, cùng một số vị trí khác.
- **Windsurf** lưu chat dưới dạng mã hóa. TokenLab giải mã bằng khóa nhúng trong language server của Windsurf. Nếu giải mã thất bại, mức dùng được ước tính từ kích thước và đánh dấu là ước tính.
- **Antigravity**: cơ sở dữ liệu proxy có số liệu thật. Transcript của IDE và cơ sở dữ liệu hội thoại không có bộ đếm token, nên token được ước tính từ văn bản (khoảng 4 ký tự mỗi token).
- **Grok** ưu tiên bộ đếm sử dụng đã ghi. Chỉ khi không có bộ đếm nào mới dùng ước tính từ văn bản chat.
- **Các agent dùng parser JSONL chung** chỉ tạo sự kiện khi log của chúng có số token tường minh. Các dòng không có trường token nhận diện được sẽ bị bỏ qua. Chưa xác nhận định dạng log của mọi agent đều có bộ đếm, nên một số agent được phát hiện có thể không hiển thị mức dùng.
- **Nguồn router** (9Router, RouterLab, LiteLLM) đọc các file cục bộ như `usage.json`, `db.json`, `usage-history.jsonl`, cơ sở dữ liệu SQLite và bản tổng hợp theo ngày. TokenLab đọc từ thư mục dữ liệu của chính agent hoặc từ file mirror trong `<thư mục dữ liệu>/mirrors/<agent>`. Không module agent nào tự tải từ server từ xa. Việc đưa file mirror vào đó do bạn tự lo (hoặc qua các script riêng của maintainer, mô tả trong [Vị trí dữ liệu và quyền riêng tư](#vị-trí-dữ-liệu-và-quyền-riêng-tư)).
- **QwenCoder Cloud** đọc các file mirror của dashboard `qwencoder.cloud`. Sự kiện của nó luôn được đánh dấu là ước tính.

Thư mục dữ liệu agent theo quy ước từng nền tảng: `%APPDATA%` và `%LOCALAPPDATA%` trên Windows, `~/Library/Application Support` trên macOS, và `$XDG_CONFIG_HOME`/`$XDG_DATA_HOME` (mặc định `~/.config` và `~/.local/share`) trên Linux, cộng với thư mục dấu chấm riêng của agent trong thư mục home. Các agent dựa trên VS Code được tìm trong global storage của Code, Code - Insiders, Code - OSS, VSCodium, Cursor, Windsurf, Trae, Void và Antigravity.

Một số agent có biến môi trường ghi đè thư mục (xem [Biến môi trường](#biến-môi-trường)).

Khi OpenClaw và Hermes cùng ghi một request, TokenLab giữ dòng của Hermes (vì nó có phần tách cache) và bỏ bản trùng của OpenClaw.

## Cách ước tính chi phí

Chi phí = (token input x giá input + token output x giá output + token cache-read x giá cache-read + token cache-write x giá cache-write) / 1.000.000. Giá tính bằng USD trên 1 triệu token. Nếu thiếu giá cache, cache read mặc định bằng 10% giá input và cache write bằng 125%.

Thứ tự tra giá cho mỗi model:

1. **Giá tùy chỉnh** do bạn đặt (trang Models, `pricing.customRates` trong cấu hình, hoặc `PUT /api/pricing`).
2. **Danh mục trực tuyến OpenRouter**, tải từ `https://openrouter.ai/api/v1/models`. Nếu OpenRouter liệt kê một model với giá $0 cả vào và ra nhưng bảng tích hợp có giá dương, giá tích hợp được dùng và sự kiện được đánh dấu là ước tính.
3. **Bảng tích hợp sẵn** (126 mục, biên dịch vào binary).
4. **Giá mặc định** $3 input / $15 output / $0,30 cache read / $3,75 cache write trên 1 triệu token. Sự kiện tính theo cách này có trạng thái `UnknownModel`.

Hành vi khác:

- Tên model được chuẩn hóa và khớp qua bí danh, khóa chính xác, khóa dài nhất được chứa trong tên, và heuristic theo họ model (ví dụ tên chứa `claude` + `sonnet` ánh xạ tới `claude-sonnet-4`).
- Các model xAI có ngưỡng ngữ cảnh dài 200.000 token sẽ nhân đôi toàn bộ giá khi prompt đạt ngưỡng đó.
- **Chi phí do router báo cáo.** `pricing.preferRouterCost` (mặc định `true`) dùng chi phí do gateway (9Router, RouterLab, LiteLLM) báo cáo khi nó dương. Chi phí router bằng $0 không bao giờ được chốt khi bảng có giá. Nếu chi phí của gateway thấp hơn 5% so với mức suy ra từ giá tích hợp, sự kiện bị đánh dấu là lệch chi phí và giữ số của gateway.
- Trạng thái giá của mỗi sự kiện là `Priced`, `Estimated`, `UnknownModel` hoặc `ZeroRate`.
- Khi giá tích hợp thay đổi (phiên bản bảng giá hiện là 11), TokenLab tính lại giá toàn bộ cache quét một lần ở lần khởi động tiếp theo.
- Agent không ghi bộ đếm được ước tính khoảng 4 ký tự mỗi token.
- Đơn vị tiền lấy từ `pricing.currency` (mặc định `USD`). TokenLab không quy đổi tiền tệ, chỉ gắn nhãn cho số tiền.

Kết quả có thể khác hóa đơn của nhà cung cấp.

## Tham chiếu CLI

Cờ viết dạng `--flag value`. Dạng `--flag=value` không được hỗ trợ. Khi không có đối số, hoặc `--help`, `-h`, `help`, TokenLab in trợ giúp và thoát với mã 0. `--version`, `-v` hoặc `version` in phiên bản.

```text
tokenlab serve [--host 127.0.0.1] [--port 3737] [--no-ui] [--open] [--no-tray]
tokenlab setup [--open] [--no-autostart] [--no-desktop] [--no-serve] [--json]
tokenlab stats [--since 24h|7d|30d] [--by agent|model|day] [--sort tokens|cost] [--json]
tokenlab cost  [--since 30d] [--json]
tokenlab scan  [--json]
tokenlab doctors [--json]            (bí danh: doctor)
tokenlab autostart [on|off|status] [--json]
tokenlab backup upload   [--token <token>] [--gist <id>] [--public] [--save-token] [--json]
tokenlab backup download [--token <token>] [--gist <id>] [--json]
tokenlab backup status   [--json]
tokenlab --version | --help
```

Không có lệnh `start`, `stop`, `open` hay `update`. Để mở trình duyệt dùng `serve --open`. Để dừng server hãy nhấn Ctrl+C hoặc dùng mục "Quit" ở khay hệ thống.

Lệnh không hợp lệ sẽ in `Unknown command: X` ra stderr, rồi in trợ giúp ra stdout và thoát với mã 1. `setup` còn nhận cờ ẩn `--from-postinstall` (đầu ra gọn, thoát mã 0 khi cổng sai) không dành cho dùng thủ công.

### `serve`

Khởi động API và dashboard.

- `--host` (mặc định `127.0.0.1`), `--port` (mặc định `3737`; giá trị không nguyên hoặc ngoài khoảng 0 đến 65535 là lỗi; 0 hoặc giá trị không phải số bị bỏ qua, nên áp dụng `TOKENLAB_PORT` rồi đến `3737`).
- `--no-ui` chỉ phục vụ API và ngầm hiểu là không có khay.
- `--open` mở trình duyệt (chỉ khi UI được bật).
- `--no-tray` tắt biểu tượng khay (tính năng chỉ có trên Windows).
- Nếu cổng đang bận lúc khởi động, việc bind được thử lại 40 lần cách nhau 150 ms (khoảng 6 giây).
- Khi khởi động nó in phiên bản, URL API (`/api/health`) và URL UI.
- Nó ghi log vào `server.txt` (xem [Vị trí dữ liệu](#vị-trí-dữ-liệu-và-quyền-riêng-tư)).

### `setup`

Bật tự chạy khi đăng nhập trên Windows, tạo shortcut Desktop và khởi động dashboard nếu chưa chạy. Cũng nhận `--host` và `--port`. Nó kiểm tra server đang chạy qua `/api/health`. Mã thoát là 0 nếu thành công, ngược lại là 1. Với `--json` nó in `ok`, `message`, `serverRunning`, `serverStarted`, `autostartEnabled`, `desktopShortcut`, `url` và `detail`.

### `stats`

Tổng hợp từ cache quét, sự kiện đã nhập và một lần quét mới, nên tổng của CLI khớp với dashboard.

- `--since` và `--until` đặt khoảng thời gian. Phần trợ giúp nêu `24h`, `7d` và `30d`.
- `--by` nhóm theo `agent` (mặc định), `model` hoặc `day`. Giá trị không nhận diện được sẽ quay về nhóm theo giờ.
- `--sort` là `cost` (mặc định) hoặc `tokens`.
- Đầu ra có dòng `TOTAL` (token, input, output, chi phí, số sự kiện), rồi mỗi nhóm một dòng.

### `cost`

`--since` mặc định là `30d` (trợ giúp cũ ghi `7d`). Cũng nhận `--until`. In tổng ước tính, phân tích theo agent kèm tỷ lệ phần trăm, và 15 model hàng đầu.

### `scan`

Chạy một lần quét và in `Scanned N events in Xms`. Với `--json`: `ok`, `eventsIngested`, `durationMs`.

### `doctors`

Báo cáo phát hiện theo từng agent: `[OK ]`, `[PATH]` hoặc `[ -- ]`, nhãn, số sự kiện và đường dẫn. Với `--json`: `platform`, `arch`, `node` (luôn là `"rust"`) và `agents`.

### `autostart`

`on` (bí danh `enable`, `install`), `off` (bí danh `disable`, `uninstall`, `remove`) và `status` (bí danh `show`, là mặc định). Chỉ Windows: các nền tảng khác chỉ báo trạng thái. `on` đăng ký hai thứ: giá trị Run HKCU `XLabToken` chạy `tokenlab ensure --login` khi đăng nhập, và Scheduled Task theo người dùng `TokenLabEnsure` (kích hoạt khi đăng nhập, lặp mỗi phút, ẩn, không cần admin) chạy `tokenlab ensure`. `off` gỡ cả hai, ghi `stop.flag`, dừng server và xóa bộ giám sát `autostart.vbs` cũ. `status` báo cả hai. Nếu không tạo được task, khóa Run vẫn hoạt động và lỗi được ghi vào `autostart.txt`.

Để thoát hẳn (đến lần đăng nhập sau), dùng **Quit** ở khay: nó ghi `stop.flag` và `ensure` sẽ không làm gì. Để gỡ hoàn toàn, chạy `tokenlab autostart off`.

### `ensure`

`tokenlab ensure [--login] [--port N]` chỉ khởi động server khi nó chưa trả lời `/api/health`. Lệnh idempotent, im lặng và rẻ; đây là thứ mà đăng nhập và scheduled task chạy. Nó không làm gì khi có `stop.flag` (`--login` xóa cờ cũ trước), chờ tối đa 150 giây cho server đang khởi động, và chỉ kill rồi khởi động lại sau 3 lần kiểm tra sức khỏe thất bại trong ít nhất 2 phút. Quyết định được ghi vào `autostart.txt`.

### `backup`

Xem [Sao lưu lên GitHub Gist](#sao-lưu-lên-github-gist).

## Cấu hình

`config.json` nằm trong thư mục dữ liệu (xem bên dưới) trừ khi `TOKENLAB_CONFIG` trỏ nơi khác. Khóa dùng camelCase. Khóa không biết được giữ nguyên. Việc ghi là nguyên tử. Bạn có thể sửa từ trang Settings hoặc qua `PUT /api/config`.

| Khóa | Ý nghĩa | Mặc định |
|---|---|---|
| `timezone` | Múi giờ IANA, `"local"` hoặc `"UTC"`. Quyết định "Hôm nay" bắt đầu lúc nào. Trên máy có độ lệch múi giờ khác UTC, giá trị `"UTC"` đã lưu sẽ bị ghi đè thành `"local"` trừ khi đặt `TOKENLAB_FORCE_UTC=1`. | `"local"` |
| `pricing.currency` | Nhãn đơn vị tiền cho chi phí | `"USD"` |
| `pricing.preferRouterCost` | Dùng chi phí do gateway báo cáo khi dương | `true` |
| `pricing.customRates` | Map tên model tới `{inputPer1M, outputPer1M, cacheReadPer1M?, cacheWritePer1M?}` | không |
| `scan.periodicEnabled` | Chạy quét nền. Quét thủ công vẫn dùng được khi tắt. | `true` |
| `scan.intervalMinutes` | Chu kỳ quét nhẹ, 1 đến 60 | `60` |
| `scan.fullIntervalMinutes` | Chu kỳ quét đầy đủ, 5 đến 1440 | `60` |
| `rateLimit.windows`, `rateLimit.models`, `rateLimit.flag.*` | Bộ bảo vệ tốc độ request và gắn cờ nhịp tự động (nhắm vào lưu lượng LiteLLM) | xem trang Settings |
| `backup.autoDaily` | Tự động sao lưu Gist hằng ngày (chỉ chạy khi đã có Gist ID và token) | `true` |
| `backup.gistId`, `backup.gistUrl`, `backup.lastBackupAt` | Trạng thái liên kết Gist | không |
| `backup.githubToken` | Token GitHub, lưu dạng văn bản thuần nếu bạn chọn lưu | không |

`host` và `port` cũng có trong `config.json` nhưng không được dùng lúc khởi động. Hãy đặt địa chỉ bind bằng `--host`/`--port` hoặc biến môi trường.

### Biến môi trường

| Biến | Tác dụng |
|---|---|
| `TOKENLAB_HOST` | Host bind mặc định (serve và setup). Ưu tiên: cờ, biến, `127.0.0.1`. |
| `TOKENLAB_PORT` | Cổng mặc định. Ưu tiên: cờ, biến, `3737`. |
| `TOKENLAB_NO_UI=1` | Chỉ API |
| `TOKENLAB_OPEN=1` | Mở trình duyệt khi `serve` |
| `TOKENLAB_NO_TRAY=1` | Tắt khay |
| `TOKENLAB_MIRROR_SCRIPTS=1` | Chủ động bật chạy script đồng bộ mirror của maintainer (mặc định tắt) |
| `TOKENLAB_DATA_DIR` | Ghi đè thư mục dữ liệu. `XLAB_TOKEN_DATA_DIR` là bí danh cũ. |
| `TOKENLAB_CONFIG` | Đường dẫn `config.json` |
| `TOKENLAB_OPENROUTER_CACHE` | Đường dẫn cache model OpenRouter |
| `TOKENLAB_FORCE_UTC=1` | Ép dùng UTC |
| `TOKENLAB_NO_SNAPSHOT` | Tắt snapshot nhị phân lúc khởi động (mọi giá trị không rỗng) |
| `TOKENLAB_TRACE=1` | Ghi log theo giai đoạn |
| `TOKENLAB_RATE_LIMIT_WINDOWS`, `TOKENLAB_RATE_LIMIT_MODELS` | Ghi đè bộ bảo vệ tốc độ |
| `XLAB_GITHUB_TOKEN`, `GITHUB_TOKEN` | Token GitHub cho sao lưu |
| `XLAB_MACHINE_ID` | Mã máy dùng trong sao lưu nhiều máy. Nếu thiếu thì dùng `COMPUTERNAME`, `HOSTNAME`, rồi hostname của HĐH. |
| `TOKENLAB_ANTIGRAVITY_DIR`, `TOKENLAB_LITELLM_DIR`, `TOKENLAB_9ROUTER_DIR`, `TOKENLAB_QWENCODER_DIR`, `TOKENLAB_XLABROUTER_DIR`, `TOKENLAB_ROUTERLAB_DIR` | Ghi đè thư mục dữ liệu của agent. RouterLab còn đọc `XLABROUTER_HOME`, `XLAB_ROUTER_HOME`, `ROUTERLAB_HOME`, `XLABROUTER_DATA_DIR` và `ROUTERLAB_DATA_DIR`. |

Biến lúc build được liệt kê trong mục [Phát triển](#phát-triển).

## Vị trí dữ liệu và quyền riêng tư

### TokenLab lưu gì

Một sự kiện sử dụng chỉ chứa metadata: id, agent, model, thời điểm, số token (input, output, cache read, cache write, tổng), chi phí ước tính, đơn vị tiền, trạng thái giá, đường dẫn workspace, đường dẫn file nguồn, số request và vài cờ. Không có trường nào chứa nội dung prompt hay phản hồi.

### File nằm ở đâu

Thư mục dữ liệu là `$TOKENLAB_DATA_DIR`, nếu không có thì `<app data>/tokenlab`, trong đó thư mục app data là:

| HĐH | Thư mục dữ liệu mặc định |
|---|---|
| Windows | `%APPDATA%\tokenlab` |
| macOS | `~/Library/Application Support/tokenlab` |
| Linux | `$XDG_CONFIG_HOME/tokenlab` hoặc `~/.config/tokenlab` |

Các file bên trong: `config.json`, `scan-cache.json`, `scan-cache.snap` (snapshot nhị phân khi khởi động), `scan-cache.json.bak`, `scan-cache.archive.json`, `imported-events.json`, `openrouter-models.json` và `mirrors/`. Dữ liệu từ tên cũ "XLab Token" (`<app data>/xlab-token`) được di chuyển một lần khi khởi động.

File log (`server.txt`, `backup.txt`, `autostart.txt`) nằm ở `%LOCALAPPDATA%\tokenlab` trên Windows, dự phòng là `%APPDATA%`, rồi `<thư mục hiện tại>/tokenlab`. Trên macOS và Linux các biến đó thường không được đặt, nên các log này nằm trong `<thư mục hiện tại>/tokenlab`. Log được xoay vòng sang `<tên>.1` khi vượt 1 MiB.

File chạy (`stop.flag`, `heartbeat.txt`, `crash.txt`, `ensure-state.txt`, và script sinh ra `desktop-launch.vbs`) dùng thư mục local app data: `%LOCALAPPDATA%\tokenlab` trên Windows, `~/Library/Application Support/tokenlab` trên macOS, và `$XDG_DATA_HOME/tokenlab` hoặc `~/.local/share/tokenlab` trên Linux.

Để xóa toàn bộ dữ liệu TokenLab: dừng server, chạy `tokenlab autostart off`, rồi xóa thư mục dữ liệu.

### Hoạt động mạng

TokenLab dùng một HTTP client (`reqwest` với rustls). Không tìm thấy phân tích, telemetry hay kiểm tra cập nhật trong mã. Đây là các lời gọi ra ngoài duy nhất:

| Lời gọi | Khi nào | Gửi gì |
|---|---|---|
| `GET https://openrouter.ai/api/v1/models` | Khi khởi động, khi `POST /api/models/refresh`, và khi trang Models cần danh mục mới. Cache 12 giờ trên đĩa, có dự phòng cache cũ. | Không có body. Không có API key. Header `Accept` và `User-Agent: tokenlab`. |
| GitHub Gist API (`https://api.github.com/gists`) | Chỉ khi bạn chạy sao lưu hoặc khôi phục Gist, hoặc khi tự động sao lưu hằng ngày đang hoạt động | JSON sao lưu, kèm token của bạn trong header `Authorization` |
| `GET http://<host>:<port>/api/health` | `tokenlab setup` kiểm tra server đang chạy | Chỉ loopback |

Không có cài đặt nào để tắt việc tải từ OpenRouter. TokenLab vẫn chạy offline nhờ cache và bảng tích hợp; để chặn request này, hãy chặn mạng.

### Script đồng bộ của maintainer (đọc trước khi chạy từ bản checkout)

Các script Python hỗ trợ cho server riêng của maintainer (`scripts/sync-vps-mirrors.py`, `scripts/sync-ubuntu-usage.py` và các script khác) nằm trong thư mục `scripts/` riêng tư, không được theo dõi và không thuộc repo công khai. Server chỉ tìm và chạy các script này (qua `python`, lúc khởi động và theo hẹn giờ) khi bạn đặt `TOKENLAB_MIRROR_SCRIPTS=1`; mặc định chúng không bao giờ chạy, kể cả từ một bản checkout có thư mục `scripts/`. Đừng bật nếu bạn chưa xem lại các script: chúng chứa địa chỉ server gán cứng và dùng một alias SSH, và cần Python cùng `paramiko`.

### Sao lưu lên GitHub Gist

```bash
tokenlab backup upload --save-token --token <github token>
tokenlab backup status
tokenlab backup download
```

- Thứ tự tìm token: `--token` (hoặc body request), `XLAB_GITHUB_TOKEN`, `GITHUB_TOKEN`, rồi `backup.githubToken` đã lưu. Cần token classic có scope `gist`.
- Gist là secret (không liệt kê công khai) trừ khi bạn truyền `--public`. Gist secret vẫn có thể được đọc bởi bất kỳ ai có URL.
- Nó dùng một file duy nhất tên `tokenlab.json`, cập nhật tại chỗ. Nếu đã có Gist ID, nội dung từ xa được tải và gộp trước, và việc tải lên bị hủy nếu bước tải đó lỗi, để không ghi đè dữ liệu của máy khác. Kích thước tối đa 50 MB.
- Bản sao lưu gồm các cài đặt di động (múi giờ, đơn vị tiền, giá tùy chỉnh, host và port, trạng thái liên kết Gist) và các bản tổng hợp sử dụng theo giờ và ngày dạng gọn. Token không bao giờ được đưa vào. Bản xuất phạm vi đầy đủ còn kèm danh mục OpenRouter và các file mirror tổng hợp gọn (file cấp request như `*.jsonl` bị loại; giới hạn 2 MB mỗi file và 8 MB tổng).
- `source_path` và `workspace` tồn tại trên sự kiện. Chưa xác minh được liệu bản tổng hợp có loại bỏ chúng hay không, nên đừng cho rằng đường dẫn file không bao giờ rời khỏi máy khi bạn dùng sao lưu Gist.
- Token chỉ được lưu dạng văn bản thuần vào `config.json` nếu bạn truyền `--save-token` (hoặc đánh dấu "Remember token locally"). Nên dùng biến môi trường.
- Tự động sao lưu hằng ngày bật mặc định nhưng chỉ chạy khi đã có Gist ID và token. Tắt bằng `backup.autoDaily: false` hoặc không cấu hình token.
- Bí danh lệnh con: `up` cho `upload`, `down` và `restore` cho `download`, `show` cho `status`. `tokenlab backup` không kèm lệnh con sẽ chạy `status`. `tokenlab backup restore` không phải lệnh riêng.

### Lưu ý bảo mật

- Server mặc định bind vào `127.0.0.1`.
- **HTTP API không có xác thực và không có CORS.** Server chỉ kiểm tra Host và Origin khi bind vào loopback (xem [Mô hình bảo mật](#mô-hình-bảo-mật)). Đừng bind vào địa chỉ không phải loopback (`--host 0.0.0.0`) trên mạng bạn không tin cậy: `PUT /api/config`, `POST /api/backup/gist`, `POST /api/backup/restore` và `GET /api/backup` sẽ bị mở ra cho mạng đó.
- `GET /api/config` không bao giờ trả về token GitHub, mà báo `hasGithubToken`.
- Để báo cáo lỗ hổng bảo mật, xem [docs/SECURITY.md](docs/SECURITY.md).

## Máy chủ MCP

`tokenlab mcp` chạy một máy chủ [Model Context Protocol](https://modelcontextprotocol.io) qua stdio, để trợ lý AI đọc dữ liệu sử dụng cục bộ của bạn, chỉnh vài cài đặt an toàn và gửi góp ý lên GitHub. Nó chỉ kết nối tới `127.0.0.1`, nên cần `tokenlab serve` đang chạy. Cổng được chọn theo thứ tự: `--port`, biến `TOKENLAB_PORT`, cổng trong cấu hình, 3737.

```bash
claude mcp add tokenlab -- tokenlab mcp      # Claude Code
```

Với các client khác (Claude Desktop, Cursor, Windsurf), dùng `{"command": "tokenlab", "args": ["mcp"]}` trong cấu hình MCP của client.

Công cụ chỉ đọc: `status`, `get_usage_stats`, `get_cost`, `get_recent_events`, `get_agents_status`, `get_pricing`, `get_config` (đã ẩn bí mật và đường dẫn), `get_design_brief`, `get_contributing`, `project_map`, `environment_info`, `draft_issue`.
Công cụ **ghi** (ghi rõ trong mô tả): `trigger_scan`, `set_pricing_overrides`, `update_config` (chỉ `timezone`, `scan.*` và `pricing.preferRouterCost`) và `create_issue` (cần `confirm:true` và GitHub CLI `gh`; là công cụ duy nhất liên hệ internet). Xem [docs/MCP.md](docs/MCP.md) để biết đầy đủ tham số, quyền riêng tư và ví dụ.

## Mô hình bảo mật

TokenLab là công cụ một người dùng, ưu tiên cục bộ. Chi tiết và cách báo lỗ hổng (GitHub private advisory) ở [docs/SECURITY.md](docs/SECURITY.md).

- Server mặc định bind `127.0.0.1`. Khi bind vào loopback, mọi request phải có `Host` là `127.0.0.1`, `localhost` hoặc `[::1]` đúng cổng của server (nếu không: `403 FORBIDDEN_HOST`), nhằm chặn DNS rebinding.
- Với request `/api/*` và mọi request không phải `GET`/`HEAD`, header `Origin` (nếu có) phải là `http://` cộng host loopback và cổng của server, và `Sec-Fetch-Site` (nếu có) phải là `same-origin` hoặc `none` (nếu không: `403 FORBIDDEN_ORIGIN`). Trang web khác vì vậy không thể đọc hay đổi dữ liệu cục bộ. `curl` và `tokenlab mcp` không gửi các header này nên không bị ảnh hưởng.
- **Không có xác thực và không có CORS.** Nếu bạn bind vào địa chỉ không phải loopback (ví dụ `--host 0.0.0.0`), các kiểm tra Host và Origin bị tắt và bất kỳ ai tới được cổng đều đọc được dữ liệu và đổi được cài đặt. Đừng làm vậy trên mạng không tin cậy.
- Token GitHub (tùy chọn, để sao lưu Gist) nên truyền qua `XLAB_GITHUB_TOKEN` hoặc `GITHUB_TOKEN`. Chỉ khi bạn yêu cầu (`--save-token`) nó mới được lưu dạng văn bản thuần trong `config.json`. API, máy chủ MCP và bản sao lưu không bao giờ trả về token.

## HTTP API

Base URL `http://127.0.0.1:3737`. Phản hồi là JSON. Lỗi có dạng `{ "error": { "code": "...", "message": "..." } }`. Route được phân phối theo phương thức và đường dẫn, nên sai phương thức trả về 404 `NOT_FOUND`. Mọi route `/api/*` trừ `/api/health` chờ tối đa 180 giây để cache lúc khởi động tải xong.

| Phương thức và đường dẫn | Mục đích |
|---|---|
| `GET /api/health` | Tình trạng và trạng thái: phiên bản, nền tảng, uptime, agent phát hiện, số sự kiện, trạng thái quét và múi giờ |
| `GET /api/stats` | Tổng hợp. Query: `since`, `until`, `groupBy` (`agent` mặc định, `model`, `day`, `hour`; khác thì 400 `INVALID_QUERY`), `sort` (mặc định `cost`), `live=0` |
| `GET /api/cost` | Báo cáo chi phí. Query: `since`, `until` |
| `GET /api/events` | Các dòng request gần đây. Query: `limit` (mặc định 100, tối đa 1000), `agent`, `since`, `until`, `live=0` |
| `GET /api/agents` | Trạng thái agent: đường dẫn phát hiện, thời điểm sự kiện cuối, số sự kiện |
| `GET /api/rpm` | Số request mỗi phút trực tiếp. Query: `minutes` (mặc định 3, từ 1 đến 30) |
| `POST /api/scan` | Quét đầy đủ. `async=1` hoặc `wait=0` trả về 202 ngay |
| `GET /api/pricing` | Danh mục model (model OpenRouter, giá tùy chỉnh, model có trong dữ liệu của bạn). `refreshOpenRouter=1` ép làm mới |
| `PUT /api/pricing` | Lưu giá tùy chỉnh. Body: `customRates` (hoặc `rates`), `replace`, `live` |
| `POST /api/models/refresh` | Ép làm mới OpenRouter |
| `GET /api/pricing/stream` | Server-sent events: các thông điệp `hello`, `pricing` và tiến độ `scan` |
| `GET /api/config`, `PUT /api/config` | Đọc và lưu gộp cấu hình |
| `GET /api/backup` | Tải JSON sao lưu. Query: `scope=settings`, `mirrors=0` |
| `POST /api/backup/gist` | Tải bản sao lưu lên Gist. Body: `token`, `gistId`, `public`, `saveToken` |
| `POST /api/backup/restore` | Khôi phục từ đối tượng sao lưu |
| `GET /api/rate-audit`, `GET /api/phanmemvip-usage` | Endpoint dành riêng, gắn với LiteLLM và một nhà cung cấp cụ thể; xem mã nguồn nếu cần |

Ví dụ:

```bash
curl "http://127.0.0.1:3737/api/stats?since=7d&groupBy=model"
```

Các trang được phục vụ tại `/` (Dashboard), `/agents`, `/model` hoặc `/pricing` (Models), và `/settings`. Với `--no-ui` chỉ còn các route API. API không có giới hạn tốc độ, giới hạn kích thước request hay nén.

## Dashboard

- **Dashboard**: bộ chọn khoảng thời gian (Hôm nay, 24 giờ, 7 ngày, 30 ngày, Toàn bộ), biểu đồ sử dụng (Tokens, Cost hoặc RPM), thẻ tổng quan, các request gần đây, và bảng phân tích (nhóm theo agent, model hoặc ngày; sắp theo chi phí hoặc tên; hiện chi phí hoặc token). Nút Refresh bắt đầu một lần quét.
- **Agents**: các agent tìm thấy trên máy này và mức chúng đã dùng, có tab lọc (All, Live, Detected, Offline) và tìm kiếm.
- **Models**: giá USD trên 1 triệu token từ OpenRouter, bộ lọc (All, Free, Seen, Custom), danh sách nhà cung cấp, sắp xếp, và một dòng để thêm model tùy chỉnh.
- **Settings**: giao diện, múi giờ, "Prefer router cost", tùy chọn quét, cài đặt giới hạn tốc độ, xuất và nhập bản sao lưu, sao lưu GitHub Gist, và thông tin hệ thống.

Giao diện sáng/tối là nút chuyển thủ công, lưu trong trình duyệt. Mặc định là sáng. Nó không theo giao diện của hệ thống.

## Kiến trúc

```
file log của agent  ->  parser (agents/)  ->  UsageEvent  ->  tính giá  ->  cache quét
                                                                              |
                                              server axum (server/)  <--------+
                                                 |-- JSON API
                                                 |-- luồng SSE
                                                 '-- UI Astro nhúng sẵn (web/dist)
```

- **Backend**: Rust (edition 2021), axum 0.8, tokio, rusqlite (SQLite đóng gói), reqwest (rustls), rust-embed. Bản release dùng fat LTO và strip symbol.
- **Frontend**: Astro (đầu ra tĩnh) trong `web/`, nhúng vào binary bằng `rust-embed`.
- **Quét**: các agent được parse song song (mặc định 4 luồng, giới hạn từ 1 đến 8), mỗi parser có timeout mặc định 10 phút. Một agent lỗi hoặc chậm không đóng góp sự kiện và không làm dừng lần quét. Parser "nhẹ" xử lý dữ liệu gần đây. Quét thủ công luôn là một lượt đầy đủ.
- **Khởi động**: cổng được bind ngay. Cache được tải ở nền. Cache ấm được phục vụ ngay cùng một lần quét nhẹ. Chỉ cache rỗng mới kích hoạt quét đầy đủ lúc khởi động.
- **Chỉ mục tăng dần**: chỉ mục `(kích thước, mtime)` cộng digest theo từng file bỏ qua file không đổi. File sửa trong 3 giây gần nhất được đọc lại.
- **Tài nguyên**: tokio chạy 2 worker thread và rayon giới hạn 2 thread. Trên Windows, các thread chạy ở mức ưu tiên dưới bình thường và bộ nhớ được thu gọn sau các lần quét nặng.
- **Lưu trữ**: cache quét là file JSON kèm snapshot nhị phân phụ (`scan-cache.snap`), chỉ được tin dùng nếu chứng minh được khớp với JSON.
- **Autostart trên Windows**: một giá trị Run HKCU chạy `tokenlab ensure --login` khi đăng nhập và scheduled task `TokenLabEnsure` chạy `tokenlab ensure` mỗi phút. `ensure` khởi động `tokenlab serve --supervised` ẩn khi không có gì trả lời, và khởi động lại server bị treo sau 3 lần kiểm tra thất bại trong ít nhất 2 phút. Nó không làm gì khi có `stop.flag`. Chỉ **Quit** ở khay (hoặc `autostart off`) ghi cờ này; Ctrl+C và tắt máy thì không, nên server quay lại ở lần đăng nhập sau.
- **Tắt máy chủ**: khi nhận tín hiệu, TokenLab ghi `stop.flag`, ghi cache xuống đĩa và đóng server. Giai đoạn êm hết hạn sau 15 giây, watchdog ép thoát ở giây 20, và tín hiệu thứ hai thoát ngay.
- **Khay (Windows)**: biểu tượng thông báo Win32 gốc. Nhấp trái mở dashboard. Nhấp phải hiện "Open Dashboard" và "Quit".

Thêm bối cảnh trong [docs/DESIGN.md](docs/DESIGN.md).

## Phát triển

```bash
# UI
cd web
npm ci               # cài đặt tái lập được từ web/package-lock.json
npm run build

# Backend
cd ../rust
cargo test           # CI đặt TOKENLAB_SKIP_WEB_BUILD=1 khi chạy test
cargo build --release
```

Biến môi trường lúc build do `rust/build.rs` đọc (chỉ bản release):

- `TOKENLAB_BUILD_WEB=1` ép build UI ở mọi profile.
- `TOKENLAB_SKIP_WEB_BUILD=1` bỏ qua.
- `TOKENLAB_REQUIRE_WEB=1` biến lỗi build UI thành lỗi thật. Nếu không, nó chỉ cảnh báo và binary chỉ phục vụ API.

Build bỏ qua bước UI khi `web/dist/index.html` mới hơn mọi thứ trong `web/src`, `web/public` và các cấu hình npm và Astro.

Phiên bản được gán cứng trong `rust/src/version.rs` cũng như `rust/Cargo.toml`, nên phải tăng cả hai bằng tay.

CI (`.github/workflows/ci.yml`) chạy khi push và pull request vào `main`, trên Ubuntu, Windows và macOS: build UI với Node 22, rồi chạy `cargo test` và `cargo build --release`. Chưa có workflow phát hành.

### Cấu trúc repo

```
rust/            Crate Rust: Cargo.toml, build.rs, src/, tests/
  src/agents/    mỗi agent một module (thư mục gốc + parser)
  src/server/    HTTP API axum, phục vụ UI nhúng
  src/cli.rs     điểm vào dòng lệnh
  src/pricing.rs bảng giá tích hợp và tính chi phí
web/             UI Astro (src/, public/)
docs/            đóng góp, bảo mật, ghi chú thiết kế, changelog
scripts/         script trợ giúp của maintainer (xem mục quyền riêng tư)
run.bat, run.sh  script chạy khi phát triển
```

## Đóng góp

Hoan nghênh issue và pull request. Vui lòng đọc [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md) và [docs/DESIGN.md](docs/DESIGN.md) trước.

- Báo lỗi và đề xuất tính năng qua mẫu issue trên GitHub: <https://github.com/quangminh1212/TokenLab/issues>.
- Để thêm agent, thêm một module trong `rust/src/agents/`, đăng ký trong `rust/src/agents/mod.rs`, và thêm fixture cùng test.
- Giữ pull request nhỏ và dùng Conventional Commits (`feat:`, `fix:`, `docs:`).
- Lịch sử phiên bản ở [CHANGELOG.md](CHANGELOG.md). Các tài liệu khác của dự án ở [docs/](docs/): [SECURITY](docs/SECURITY.md), [CODE_OF_CONDUCT](docs/CODE_OF_CONDUCT.md), [AUTHORS](docs/AUTHORS.md) và [ATTRIBUTION](docs/ATTRIBUTION.md).

## Xử lý sự cố

- **Cổng đã được dùng.** `serve` thử lại khoảng 6 giây rồi thất bại. Chọn cổng khác bằng `--port` hoặc `TOKENLAB_PORT`, hoặc dừng tiến trình kia.
- **Server cứ tự chạy lại sau khi tôi dừng nó (Windows).** Scheduled task khởi động lại nó trong vòng một phút. Thoát qua khay (ghi `stop.flag` đến lần đăng nhập sau), hoặc chạy `tokenlab autostart off` để gỡ autostart hẳn.
- **Một agent hiện `--` hoặc không có sự kiện.** Chạy `tokenlab doctors` và kiểm tra đường dẫn. Nếu agent lưu dữ liệu ở chỗ bất thường, đặt biến ghi đè thư mục của nó. Agent dùng parser chung chỉ đếm các dòng có số token.
- **Số liệu khác dashboard của nhà cung cấp.** Chi phí là ước tính từ bảng giá. Xem giá được dùng ở trang Models, và thêm giá tùy chỉnh nếu cần.
- **Tổng thay đổi sau khi cập nhật.** Khi phiên bản bảng giá tích hợp đổi, toàn bộ cache được tính giá lại một lần.
- **Các trang dashboard không tải nhưng `/api/health` chạy được.** Binary được build không có UI. Build lại với `TOKENLAB_BUILD_WEB=1` (hoặc `TOKENLAB_REQUIRE_WEB=1` để báo lỗi rõ ràng).
- **Log ở đâu?** `server.txt` trong `%LOCALAPPDATA%\tokenlab` trên Windows. Trên macOS và Linux nằm ở `<thư mục hiện tại>/tokenlab`. Đặt `TOKENLAB_TRACE=1` để ghi log theo giai đoạn.
- **Lần khởi động đầu chậm sau khôi phục hoặc với lịch sử rất lớn.** Lần quét đầy đủ đầu tiên có thể mất thời gian. Các lần khởi động sau dùng cache và snapshot.

## Câu hỏi thường gặp

**TokenLab có gửi dữ liệu sử dụng của tôi đi đâu không?** Mặc định thì không. Các request ra ngoài duy nhất là danh sách model của OpenRouter và, nếu bạn thiết lập, sao lưu GitHub Gist. Xem [Hoạt động mạng](#hoạt-động-mạng).

**Nó có đọc prompt của tôi không?** Sự kiện chỉ lưu số token và metadata, không có trường chứa nội dung prompt hay phản hồi. Parser có đọc file phiên làm việc của agent để trích xuất số đếm.

**Có chạy trên macOS và Linux không?** Bộ quét, server, CLI và dashboard chạy đa nền tảng, và CI build, test trên cả ba. Khay và tự chạy khi đăng nhập chỉ có trên Windows.

**Đây có phải công cụ thanh toán không?** Không. Nó ước tính chi phí từ số token và giá công khai.

**Làm sao thêm giá cho model?** Dùng trang Models, sửa `pricing.customRates` trong `config.json`, hoặc `PUT /api/pricing`.

**Chạy không giao diện được không?** Được: `tokenlab serve --no-ui` (hoặc `TOKENLAB_NO_UI=1`) chỉ phục vụ API.

## Giấy phép

MIT. Xem [LICENSE](LICENSE).

## Tuyên bố miễn trừ

TokenLab đọc các file sử dụng cục bộ do công cụ bên thứ ba ghi ra. Định dạng của chúng có thể thay đổi mà không báo trước. Số token và chi phí chỉ là ước tính tốt nhất có thể và có thể khác với thanh toán chính thức.
