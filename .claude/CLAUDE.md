# CLAUDE.md

這個 repo 是在 Mac 上管理 Kobo 上 [Zen 閱讀器](https://github.com/chenshenyi/Zen) 的工具，Rust 寫的：平常用的是打包好的視窗 app「Zen 管理.app」（Slint，畫面在 `ui/`），
同一支執行檔帶子命令時是命令列版（`zen-management <子命令>`）；兩邊都呼叫 `actions/` 的同一個函式（先預覽、確認後執行）。前身是 Kobo 管理（KoboManagement），2026-12 改成只管 Zen：
Kobo 原廠書庫、書櫃、筆記、書封、字型、閱讀統計、Kobo 設定的管理都拿掉了。
Kobo 以 USB 連線、掛載在 `/Volumes/KOBOeReader` 時使用，會直接寫 Kobo 上的檔案，改動要保守。

## 文件分工

- `README.md` 只寫給使用者：功能、安裝、用法摘要、已知限制、備份位置。開發內容不放 README。
- `docs/development.md`：環境、mise 任務、改動流程、程式結構。
- `docs/cli.md`：每個子命令的規則、輸出與結束碼；`docs/gui.md`：視窗每一頁的行為。
- Zen 在 Kobo 上的檔案格式（`library.json`、`settings.toml`、識別碼）以 Zen repo 的 `docs/formats.md` 為準，這裡的 `zen/` 照它讀寫；
  兩邊改格式要一起改、升 `version`。
- 改了行為就改對應的文件；使用者看得到的限制同時更新 README 的「已知限制」。

## 工作方式

**從最新的 `master` 開分支、一個主題一支 PR，不直接 push `master`。** commit 分主題，訊息寫清楚「為什麼」，尤其是實測出來的 Kobo／FAT 行為。
推之前跑 `mise run check`，必須全過；CI（`.github/workflows/ci.yml`）在 macOS 上跑同樣的 `check`。
`mise install` 會把 git hooks 指到 `.config/git/hooks`：commit 前擋下沒走 Git LFS 的大檔與密鑰，push 時上傳 LFS 物件。
**測試資料一律合成**（`tests/kobo-fixture/`）：真機的書名、書櫃名、人名、序號、帳號不進 repo（含 PR 描述、issue 與截圖）。

## 硬規則

1. **一律 `mise run <task>`**（`mise tasks` 列出全部，設定在 `.config/mise/config.toml`）。
2. **根目錄保持乾淨**：工具設定放 `.config/`、Claude 相關放 `.claude/`、打包素材放 `packaging/`、文件放 `docs/`、GitHub 的設定放 `.github/`；見 `.claude/rules/repo/folders.md`。
3. **資料夾項目數**：檔案與子資料夾分開算，超過 5 個考慮再分一層、超過 12 個一定要拆；`.rs` 檔不超過 400 行（`mise run tree`）。
4. **Lint 只能更嚴**：`Cargo.toml` 的 `[lints]` 與 `.config/clippy.toml` 不放寬；例外用最小範圍的 `#[expect(..., reason = "...")]`，不寫 `#[allow]`。
5. **本機資訊不進 git**（`.claude/rules/repo/local-knowledge.md`）。
6. **二進位素材走 Git LFS**（`.gitattributes`）；SVG 是文字，照一般檔案。
7. **外部工具放 mise 的 `[tools]` 固定版本**（kaf-cli、OpenCC），以子行程呼叫，不放進 repo 或 .app；執行時在 `PATH`、Homebrew 與 mise 的 `latest` 位置找。
8. **所有功能都要做進視窗**：GUI 只做輸入與確認，邏輯呼叫跟 CLI 相同的函式。

Rust 的細則在 `.claude/rules/code/`（碰到 `.rs`、`.slint` 自動載入）。

## 裝置的硬規則

細節在 `.claude/rules/code/rust.md` 第 6 節。

1. **寫 Zen 的書目與設定一律經 `zen::storage::write`**：比對讀取時的雜湊、備份到電腦（`backups/catalog/` 等）、暫存檔 rename 取代、寫後比對、不符時換回。
   書目寫入前先過 `Catalog::check`（欄位不重複、單一值、型別相符）；讀不懂或版本較新的書目拒絕改寫。
2. **複製到 Kobo 的書檔**走暫存檔 rename、寫後比對雜湊；一批裡任何一本失敗就刪掉這次複製的，書目不寫。
3. **Kobo 原廠資料庫只在「從 Kobo 搬移」時寫**：把使用者書櫃與書櫃內容標記刪除（`_IsDeleted='true'`、`_IsSynced='false'`，不實際刪列），
   一律經 `device::database::write_database`；唯讀查詢讀暫存複本。原本的書檔不動。
4. **不碰韌體擁有的目錄**：`.kobo/iink`、`.kobo/dict`、`fonts/kobo`、`.kobo/certificates`、`device.salt.conf`。
5. **Zen 的檔案位置**：設定 `.config/zen/`、書庫 `.local/share/zen/`（`books/`、`library.json`、`progress/`、`ink/`）、
   快取 `.cache/zen/`、記錄 `.local/state/zen/`、程式 `.adds/zen/`；`progress/`、`ink/` 是 Zen 寫的，這裡不改。

## 電腦上的檔案位置（XDG）

備份在 `${XDG_DATA_HOME:-~/.local/share}/zen-management/backups/{db,catalog,settings}`；
從 Kobo 移除的東西放 `~/zen-removed/<日期>/`（`paths::Local`）。測試一律用 `Local::under(暫存目錄)`，不寫真的家目錄。

## 實測過的行為（從 Kobo 管理沿用）

- `KoboReader.sqlite` 是 WAL 模式。在 macOS 上開啟裝置（FAT）上的資料庫，關閉後 `-wal`／`-shm` 不會被刪掉；唯讀模式（`mode=ro`）直接開不起來。
- FAT 上 macOS 的 `._*` 跟主檔綁在一起：刪掉主檔，對應的 `._` 檔會一起消失。
- 在 Finder 刪除裝置上的檔案只會搬到 `.Trashes/<uid>`，不清垃圾桶就一直佔空間。
- macOS 的權限保護（TCC）可能不讓 terminal 讀 `/Volumes/KOBOeReader/.Trashes`；掃描時略過讀不到的目錄。
- 2026-11-24 在 FAT32 磁碟映像實測：暫存檔 rename 取代、fsync、失敗還原都正常。
- 2026-11-25 實測 `diskutil`：`info -plist <掛載點>` 的 `RemovableMediaOrExternalDevice`、`Ejectable` 都是 true；有程式開著檔案時
  `diskutil eject` 結束碼 1，訊息含 `dissented by PID …`（`device/eject.rs`）。
- 2026-11-25 查真機快照（韌體 4.38）：側載書的 `Series`／`SeriesNumber` 沒有系列時是 NULL；`Attribution` 是一個字串（多位作者不拆）。
