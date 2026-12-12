---
paths:
  - "**/*.rs"
  - "ui/**/*.slint"
  - "Cargo.toml"
---

# Rust 守則

適用範圍：`src/`、`ui/`、`build.rs`。lint 與例外寫法見 `lints.md`，註解與命名見 `comments.md`。

## 1. 執行與驗證

- Rust 版本以 `.config/mise/config.toml` 為準，一律經 mise：打包用 `mise run package`，命令列版用 `mise run zen -- <子命令>`。
- 改完跑 `mise run check`（格式、LFS 大檔、密鑰、資料夾規模、clippy、測試、cargo-deny、cargo-machete），必須全過。
- **重構要證明輸出不變**：用 `git worktree` 或 `git show` 取出改前版本編譯，對同一批輸入跑新舊兩版，stdout、stderr、exit code 用 `cmp` 逐位元組比對。
  有寫入的指令在假 Kobo 的複本上跑（`--volume` 指向複本、`HOME` 與 `XDG_*` 指到暫存目錄，備份才不會進真的 `~/.local/share/zen-management/backups`），
  比對 Kobo 上的檔案內容與清單。比對資料放 `build/`（gitignored）。有意的行為差異寫在 commit 訊息。
- 新增依賴要寫一行註解說明用途；`mise run deny` 擋掉沒人維護或授權不符的依賴（例：chrono 被標記沒人維護，改用 jiff）。

## 2. 錯誤模型

- 純函式預期中的失敗回傳 `Result<T, String>`（原因字串），保留原因，不要只轉印錯誤型別名稱。
- 有副作用的函式回傳 `Outcome<T>`（`Result<T, Problem>`，`src/problem.rs`）：`Usage` 印該子命令用法（exit 2），
  其他印訊息到 stderr、以 `Problem::exit_code` 結束（`Fatal` 1、寫入前檢查沒過 `Refused` 3、已還原 `Restored` 4、還原失敗 `RestoreFailed` 5）。
  只在 `main` 決定怎麼結束，helper 不呼叫 `process::exit`。
- I/O 錯誤在該函式轉成 `Problem`，訊息寫清楚是哪個檔案、哪一步（例：`寫入 … 失敗（Kobo 上的檔案沒有變更）：…`）。

## 3. 結構

- **functional core, imperative shell**：解析、規劃（`plan_*`）、排版（`*_lines`）是純函式，回傳資料或文字行，不在裡面印出。
- CLI 與視窗共用的動作放 `actions/`：同一個函式帶 `apply: bool`，先預覽、確認後再執行，回傳 `Report`（文字行與 `pending`）。
  `cli/` 只做參數解析與印出，`gui/` 只做輸入與確認，都不另寫一份邏輯。領域邏輯放對應模組（`zen/`、`library/`、`import/`、`migrate/`、`maintenance/`、`device/`）。
- 會跑外部工具或寫入的長工作用 `Gui::spawn`（`gui/shell.rs`）在背景執行緒跑，完成後經 `background-finished` 回 UI 執行緒，不卡住事件迴圈。
- 外部指令（macOS 內建的 `curl`、`tar`、`ditto`、`diskutil` 等）一律 `Command::new(程式).args([...])`，不經 shell。

## 4. 型別

- 不留 magic value：字串常數、欄寬等用 `const`，成組的值用 `enum`（附 `label()`／`name()`）。
- 輸出順序要穩定時用 `BTreeMap`／`BTreeSet`。要跟 Kobo 的 SQLite（binary collation＝UTF-8 位元組順序）一致時用 `String` 的 `Ord`；
  給人看的書名、檔名順序用 `device::natural::natural_order`（zh-TW 排序＋數字照數值）。
- 路徑用 `Path`／`PathBuf`；接副檔名用 `device::layout::sidecar`（`with_extension` 遇到名稱含「.」會截斷）。Kobo 上「/」分隔的相對路徑用 `layout::posix_*`。

## 5. 視窗（Slint）

- 畫面在 `ui/*.slint`，一頁一個檔放 `ui/pages/`；顏色、圓角、字級一律用 `Theme`（`ui/theme.slint`），不寫死色碼。
- 改完 UI 要實際開視窗截圖看過，深淺色都要能讀。測試寫入時用 `ZEN_VOLUME=<假 Kobo>` 開視窗、`HOME` 與 `XDG_*` 指到暫存目錄，不在實機上按確認。

## 6. 裝置安全

- **有副作用的子命令預設只預覽**，帶 `--apply` 才執行；預覽與執行列出的動作必須一致。視窗一律先顯示計畫、按確認才執行。
- **寫 Zen 的書目與設定（`library.json`、`settings.toml`）一律經 `zen::storage::write`**：比對讀取時的雜湊（之後被改過就 `Refused`）、
  備份到電腦、暫存檔 rename 取代、寫後讀回比對、不符時從備份換回。書目寫入前先過 `Catalog::check`（欄位不重複、單一值、型別相符）；
  讀不懂或版本較新的書目拒絕改寫。
- **複製書到 Kobo** 經 `zen::books::copy_in`（暫存檔 rename、寫後比對雜湊）；一批之中任何一本失敗就刪掉這次複製的，書目不寫。
- **`KoboReader.sqlite` 只在「從 Kobo 搬移」時寫**：標記使用者書櫃與書櫃內容刪除（`_IsDeleted='true'`、`_IsSynced='false'`，不實際刪列），
  一律經 `device::database::write_database`（備份、本機複本上交易、比對雜湊、整檔換回）。唯讀查詢讀暫存複本（`device::sqlite::read_copy`）。原本的書檔不動。
- **CLI 寫入成功後才印「已…」的動作清單**；失敗時 stdout 不宣稱做完了。
- 清理只刪明確列舉的殘留類型（`maintenance::junk::JunkKind`），垃圾桶只清內容、保留目錄本身。
- 不碰韌體擁有的目錄：`.kobo/iink`、`.kobo/dict`、`fonts/kobo`、`.kobo/certificates`、`device.salt.conf`；也不改 Zen 自己寫的 `progress/`、`ink/`。
- 刪除時容忍「檔案已不存在」（FAT 上刪主檔會連帶移除 `._` 檔）；讀不到的目錄（macOS 權限）略過，不整個失敗。

## 7. 測試

- 單元測試寫在各模組的 `#[cfg(test)] mod tests`，測純函式；需要 Kobo 原廠資料庫的用 `tests/kobo-fixture/`（合成）。不依賴時間、不碰實機。
- 需要檔案系統的用 `tempfile::tempdir()`，電腦上的位置用 `paths::Local::under(暫存目錄)`。
- 還原修正要會變紅；失敗案例斷言原因字串；多組輸入用陣列迴圈並在 assert 訊息帶出輸入。

## 8. 行數是成本

新增 helper、模組或抽象前，先確認它能移除等量以上的程式碼，或換到型別安全這類明確的好處。
