# 命令列

`zen-management <子命令> [--volume <掛載點>]`；`--volume` 預設 `/Volumes/KOBOeReader`。開發時用 `mise run zen -- <子命令>`。

有副作用的子命令沒帶 `--apply` 只印出將執行的動作；帶了才執行，成功後才印「已…」。

## 結束碼

| 碼 | 意思 |
|---|---|
| 0 | 成功 |
| 1 | 無法完成（找不到 Kobo、讀不到檔…）；Kobo 沒有變更，除非訊息另外說明 |
| 2 | 參數有誤 |
| 3 | 拒絕：寫入前的檢查沒過（上次寫入中斷的暫存檔、讀取後被改過、空間不足、書目格式較新…），Kobo 沒有變更 |
| 4 | 寫入失敗，已從備份還原 |
| 5 | 寫入失敗且還原失敗；照訊息手動還原 |

## migrate：從 Kobo 搬移

讀 Kobo 原廠資料庫（暫存複本）裡的側載書（`ContentType` 6、`ContentID` 以 `file:///mnt/onboard/` 開頭）：

- 只搬 EPUB（含 `.kepub.epub`）與 PDF；其他格式、找不到的檔列在「略過」。
- 位置：`Books/` 底下的保留資料夾結構（`Books/小說/甲.epub` → `books/小說/甲.epub`），其他（例如 Google Drive 下載的）放最上層；
  檔名已被用掉時加「 (2)」。
- 同一本書有兩份：`Books/` 外（例如 Google Drive 下載的原檔）一本、`Books/` 裡同名（不含副檔名，`.kepub.epub` 整個算副檔名）一本時，
  用 `Books/` 的（舊版匯入時轉成 kepub 或 PDF 最佳化過的，Zen 的進度與筆跡跟著它），另一份的書名、作者、系列、書櫃補進來，
  另一份列在「略過」。作者是 `YSTYLE`（kaf-cli 沒帶 `-author` 時的預設值）的不算作者。
- 書的識別碼（Zen 的規則：大小＋開頭 64 KiB 的 FNV-1a）已在書目裡的略過；已在 Zen 書檔資料夾、書目沒有的只加進書目，不再複製。
- 欄位：`書名`（單一、當書名）、`作者`（可多個、小字；Kobo 的作者是一個字串，不拆）、`書櫃`（可多個、不顯示）；
  有任何一本有系列時另加 `系列`（單一、小字）與 `集數`（數字）。書目已有同名欄位但型別或單複數不合時拒絕（exit 3）。
  書名是空的時用檔名。書櫃只算沒標記刪除的。
- `--apply`：檢查空間（要複製的大小＋16MB）→ 逐本複製（暫存檔 rename、比對雜湊）→ 寫書目（`zen::storage::write`）→
  把 Kobo 所有使用者書櫃與書櫃內容標記刪除（`write_database`）。複製或寫書目失敗時刪掉這次複製的檔；
  標記書櫃失敗時書已搬好，重跑只會再標記。`--keep-shelves` 不動 Kobo 的資料庫。

## clean：清理 macOS 的殘留

刪掉 `._*`、`.DS_Store`、`.Trashes` 的內容、`.Spotlight-V100`、空的 `-wal`，並建立 `.metadata_never_index`、`.fseventsd/no_log`。
掃描之後 Kobo 重新連線過就拒絕（exit 3）。

## eject：退出 Kobo

只對外接或可卸除磁碟的掛載點執行 `diskutil eject`（不強制）。有上次寫入中斷留下的暫存檔（`*.kobo-writing`，在 Kobo 資料庫旁或 Zen 的資料夾裡）時
拒絕，`--ignore-interrupted` 照樣退出。

## paths

列出電腦上（備份、移除的檔案、視窗設定）與 Kobo 上（Zen 的設定、書目、書檔、記錄檔、程式）的位置。
