# 開發

## 環境

需要 macOS 與 [mise](https://mise.jdx.dev)。新 clone 先 `mise trust && mise install`：裝好 `.config/mise/config.toml` 固定版本的
Rust、OpenCC、打包與檢查工具，並把 git hooks 指到 `.config/git/hooks`（commit 前擋下沒走 Git LFS 的大檔與密鑰，push 時上傳 LFS 物件）。

所有操作都走 `mise run <task>`，`mise tasks` 列出全部；常用的：

| 任務 | 做什麼 |
|---|---|
| `mise run zen -- <子命令>` | 跑命令列版（程式有改動會先重新編譯） |
| `mise run fmt` | 格式化（一定用這個，`cargo fmt` 不讀 `.config/rustfmt.toml`） |
| `mise run check` | push 前：格式、大檔、密鑰、資料夾規模（`tree`）、clippy、測試、依賴（`deny`、`machete`）；CI 在 macOS 上跑同一個 |
| `mise run package` | 打包成 Zen 管理.app 並裝到 `~/Applications`；會先在 Zen 的 repo（`ZEN_REPO`，預設 `../Zen`）跑 `mise run build`，把發佈檔放進 .app |
| `mise run release` | 發佈到 GitHub release（`packaging/release.sh`）：沒有未 commit 的改動、HEAD 等於 `origin/master`、`v<Cargo.toml 的 version>` 沒發佈過才繼續；打包、壓成 `Zen-Management-macos-arm64.zip`（檔名固定，`releases/latest/download/` 一直指向最新版）、產生 `.zip.sha256`（shasum 格式），以 `gh release create` 上傳。app 的「檢查更新」（`self-update`）靠這兩個檔；再發佈先升 version |

## 改動流程

從最新的 `master` 開分支，一個主題一支 PR；push 前 `mise run check` 必須全過。改了行為就改對應的文件
（`docs/cli.md`、`docs/gui.md`，使用者看得到的限制寫進 README 的「已知限制」）。

## 測試

- 單元測試在各模組的 `#[cfg(test)] mod tests`（較長的放同資料夾的 `tests.rs`）。
- 需要 Kobo 原廠資料庫的測試用 `tests/kobo-fixture/`（`schema.sql` 是韌體 4.38 的結構、`data.sql` 是合成的內容）；測試資料一律合成。
- 寫電腦上的檔案（備份、移除的東西）一律經 `paths::Local`，測試用 `Local::under(暫存目錄)`。

## 視窗

- 沒帶子命令時開視窗（`cargo run`）。`ZEN_VOLUME=<資料夾>` 換掉 Kobo 的位置，可以對合成的假 Kobo 試。
- 畫面在 `ui/`（`app.slint` 是入口、每頁一個檔在 `ui/pages/`），由 `build.rs` 以 cupertino 樣式編譯。
- 下拉選單一律用自己畫的 `Select`（`ui/controls.slint`），外觀跟輸入框一致，不用 std-widgets 的 ComboBox；拖曳排序（欄位頁、按鈕列）共用 `DragHandle`／`DragList`。
- 每個改動都是 `actions/` 的同一個函式先跑一次預覽（`apply` 是 false），確認後在背景執行緒再跑一次（true），
  結果回到 UI 執行緒顯示並重新讀取（`gui::shell::Gui::propose`）。
- Slint 的 Royalty-free License 要求顯示 Slint 的標示：「Kobo」頁底部的 `AboutSlint` 不可移除。

## 程式結構

| 模組 | 內容 |
|---|---|
| `actions/` | 命令列與視窗共用的動作：同一個函式預覽、再執行，回傳要顯示的文字 |
| `cli/` | 參數解析與輸出 |
| `gui/` | 視窗：狀態、對話框與背景工作（`shell`）、Slint 產生的型別（`ui`）、各頁的事件（`pages/`）；畫面在 `ui/` |
| `library/` | 書庫：列出與找書（`mod.rs` 的 `Session`）、排序與篩選（`order`）、欄位（`fields`）、值（`values`）、移除（`removing`）、換書檔並搬進度與筆跡（`replacing/`；修復 PDF 在 `replacing/pdf`，重新產生小說在 `replacing/novel`） |
| `import/` | 匯入書：計畫與執行（`mod.rs`）、txt 轉文字 EPUB（`text/`）、簡轉繁與外部工具（`converters`、`tools`）、PDF 最佳化與修復掃描（`pdf/`，修復在 `pdf/repair/`） |
| `migrate/` | 從 Kobo 搬移：讀 Kobo 原廠資料庫（`kobo`）、算計畫（`plan`）、文字（`report`）、執行（`mod.rs`） |
| `zen/` | Zen 在 Kobo 上的位置（`layout`）、識別碼（`identity`）、書目（`catalog`）、書檔資料夾（`books`）、保護的寫入（`storage`）、設定（`settings`）、螢幕保護圖（`screensaver/`）、安裝（`install`；下載發佈檔 `release`、NickelMenu `nickelmenu`） |
| `device/` | Kobo 磁碟：目錄結構（`layout`）、原廠資料庫的寫入流程（`database/`）、唯讀查詢（`sqlite`）、退出（`eject`）、自然排序（`natural`）、大小與容量（`report`） |
| `maintenance/` | 清理 macOS 的殘留（`junk`、`trash`） |
| `paths/` | 電腦上的位置（XDG） |
| `update/` | 這個 app 的自我更新：查最新版本、下載並比對雜湊（`mod.rs`）、目前的 .app、解開與取代（`bundle`） |
| `problem.rs` | 錯誤與結束碼 |
