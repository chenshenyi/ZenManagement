# 安全性問題回報

Zen Management 會直接寫入 Kobo 上 Zen 的書目、設定與書檔，從 Kobo 搬移時也會改寫 Kobo 原廠資料庫（`KoboReader.sqlite`），安裝時會從 GitHub 下載 Zen 與 NickelMenu 的發佈檔放上 Kobo；電腦上會存這些檔的備份。
下列問題請**私下回報，不要開公開的 issue**：

- 可能損壞或遺失 Kobo 上資料的情況（寫入流程、備份或還原沒有照說明運作）。
- 洩漏個人資料：備份、錯誤訊息的內容透露了不該出現的帳號、序號、設定檔鍵名等。
- 讀取書檔、圖片、SVG、zip（epub）時可被惡意檔案利用的問題（例：讀到外部檔案、路徑穿越、耗盡記憶體）。
- 下載與安裝：發佈檔沒有確實比對（例：NickelMenu 的 SHA-256）、解開壓縮檔時寫到預期之外的位置。
- repo 或 commit 歷史裡的密鑰或個人資料。

## 怎麼回報

到這個 repo 的 **Security → Report a vulnerability**（GitHub 的 private vulnerability reporting）送出報告，寫明：

1. 版本（`git rev-parse HEAD` 的 commit）、macOS 版本、Kobo 機型與韌體版本。
2. 重現步驟與實際發生的事。
3. 影響：會改到 Kobo 上的什麼、或會透露什麼資料。

**不要附上真實的 `KoboReader.sqlite`、`library.json` 或含書名、帳號的截圖。** 需要資料時請用
`tests/kobo-fixture/` 的假 Kobo 重現，或把內容換成合成資料。

這是個人維護的專案，沒有固定的回應時間；確認問題後會在修正釋出時一併說明。

## 支援的版本

只修 `master` 的最新版本。
