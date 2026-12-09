# 開發

## 環境

`mise trust && mise install`：裝好 Rust、轉檔工具、檢查工具，並把 git hooks 指到 `.config/git/hooks`。

| 任務 | 做什麼 |
|---|---|
| `mise run zen -- <子命令>` | 跑命令列版 |
| `mise run fmt` | 格式化（一定用這個，`cargo fmt` 不讀 `.config/rustfmt.toml`） |
| `mise run package` | 打包成 Zen 管理.app 並裝到 `~/Applications`；會先在 Zen 的 repo（`ZEN_REPO`，預設 `../Zen`）跑 `mise run build`，把發佈檔放進 .app |
| `mise run check` | commit 前：格式、大檔、密鑰、資料夾規模、clippy、測試、依賴 |

## 測試

- 單元測試在各模組的 `#[cfg(test)] mod tests`。
- 需要 Kobo 資料庫的測試用 `tests/kobo-fixture/`（`schema.sql` 是韌體 4.38 的結構、`data.sql` 是合成的內容）。
- 寫電腦上的檔案（備份）一律經 `paths::Local`，測試用 `Local::under(暫存目錄)`。

## 視窗

- 沒帶子命令時開視窗（`cargo run`）。`ZEN_VOLUME=<資料夾>` 換掉 Kobo 的位置，可以對合成的假 Kobo 試。
- 每個改動都是 `actions/` 的同一個函式先跑一次預覽（`apply` 是 false），確認後在背景執行緒再跑一次（true），
  結果回到 UI 執行緒顯示並重新讀取（`gui::shell::Gui::propose`）。
- 每 2 秒看一次 Kobo 有沒有接上或拔掉，有變化就重新讀取。
- Slint 的 Royalty-free License 要求顯示 Slint 的標示：「Kobo」頁底部的 `AboutSlint` 不可移除。

## 程式結構

| 模組 | 內容 |
|---|---|
| `actions/` | 命令列與視窗共用的動作：同一個函式預覽、再執行，回傳要顯示的文字 |
| `cli/` | 參數解析與輸出 |
| `gui/` | 視窗：狀態、對話框與背景工作（`shell`）、各頁的事件（`pages/`）；畫面在 `ui/` |
| `library/` | 書庫：列出與找書（`mod.rs` 的 `Session`）、欄位（`fields`）、值（`values`）、移除（`removing`）、換書檔並搬進度與筆跡（`replacing`；修復 PDF 在 `replacing/pdf`，重新產生小說在 `replacing/novel`） |
| `migrate/` | 從 Kobo 搬移：讀 Kobo 資料庫（`kobo`）、算計畫（`plan`）、文字（`report`）、執行（`mod.rs`） |
| `zen/` | Zen 在 Kobo 上的位置（`layout`）、識別碼（`identity`）、書目（`catalog`）、書檔資料夾（`books`）、保護的寫入（`storage`）、安裝（`install`）、設定（`settings`） |
| `device/` | Kobo 磁碟：路徑、資料庫的寫入流程（`database/`）、唯讀查詢（`sqlite`）、退出（`eject`） |
| `import/` | 匯入書：計畫與執行（`mod.rs`）、文字轉檔與外部工具（`converters`、`tools`）、PDF 最佳化與修復掃描（`pdf/`，修復在 `pdf/repair/`） |
| `maintenance/` | 清理 macOS 的殘留 |
| `paths/` | 電腦上的位置（XDG） |
| `problem.rs` | 錯誤與結束碼 |
