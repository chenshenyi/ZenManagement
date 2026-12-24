# Zen Management

在 Mac 上管理 Kobo 上的 [Zen 閱讀器](https://github.com/chenshenyi/Zen)：Kobo 用 USB 接上、在 Kobo 上按「連線」之後使用。

## 功能

- **從 Kobo 搬移**（`migrate`）：Kobo 原廠書庫裡側載的 EPUB、PDF 複製到 Zen 的書庫，書名、作者、系列與書櫃寫成 Zen 的自訂欄位，
  然後把 Kobo 的書櫃標記刪除（`--keep-shelves` 不動書櫃）。原本的書檔不動；可以重跑，已搬過的書會略過。
- **書庫**：自訂欄位（`fields`：新增、改名、刪除、改型別或單複數、顯示方式與順序）、
  列出書（`books`；視窗裡可以跟 Zen 一樣排序、篩選）、改書的值（`set`；多本一次改：`set-batch`）、移除書（`remove`，書檔移到電腦的 `~/zen-removed/`）、
  整理書籤與跳轉標記（`marks`：列出、刪除、替跳轉標記改名）。
  沒有內建的書名、作者欄位，全部由你定義（文字、數字或標籤）；Zen 依這些欄位顯示、排序、篩選（可篩出「未設定」的書）。
- **修復掃描的 PDF**（`repair-pdf`：拉正歪斜、去掉陰影、重畫五線譜的線、裁白邊、拉開對比）與**優化格式**（`rebuild-novel`：照新的切章節規則重新產生小說的 EPUB）：
  原檔備份到電腦，閱讀進度與筆跡跟著搬。
- **匯入書**（`import`）：EPUB、PDF（可選最佳化成 Sage 螢幕大小的灰階圖，或修復掃描）、TXT（自動判斷編碼、簡轉繁、轉成 EPUB）直接放進 Zen 的書庫，
  可同時指定欄位值；不用退出重新連線。
- **演出清單**（`setlist`）：分場次排曲序，Zen 用「演出清單」模式照著列出、翻頁接下一首。
- **螢幕保護**（`screensaver`）：加入 PNG、JPEG 當 Zen 的休眠畫面（轉成灰階、Sage 螢幕大小的 PNG），移除的移到電腦的 `~/zen-removed/`。
- **Zen 的設定**（`settings`）：字級、行高、段距、直排、留白、筆粗、重刷頻率、方向、自動休眠、先關前光與自動關機的時間、省電模式、閱讀時下方的按鈕（例如把旋轉換成翻轉）、前光、書庫排序（篩選在 Zen 上勾選）。
- **安裝 Zen**（`install-zen`）：安裝或更新 Kobo 上的 Zen（只支援 Kobo Sage）；Kobo 上沒有 NickelMenu 時一起裝（下載官方 release 的安裝檔，退出 USB 後 Kobo 自己安裝並重新開機）。韌體更新後「Zen」按鈕不見時用「重新安裝 NickelMenu」（`install-nickelmenu`）。
  一律下載 [Zen 最新的 release](https://github.com/chenshenyi/Zen/releases/latest)，跟發佈附的 SHA-256 相符才安裝；要連得上網路。
- **清理**（`clean`）：刪掉 macOS 在 Kobo 上留下的 `._*`、`.DS_Store`、Finder 垃圾桶與 Spotlight 索引，並停止索引。
- **退出**（`eject`）：安全退出 Kobo。

視窗版（「Zen 管理.app」）每個功能都有，改動前先顯示預覽、確認後才寫；命令列版有副作用的子命令沒帶 `--apply` 只預覽。

## 安裝與使用

### 從 GitHub release 安裝（Apple 晶片的 Mac）

1. 到 [最新的 release](https://github.com/chenshenyi/ZenManagement/releases/latest) 下載 `Zen-Management-macos-arm64.zip`，解開後把「Zen 管理.app」放進「應用程式」（或 `~/Applications`）。
2. app 沒有經過 Apple 公證：第一次打開時 macOS 可能說無法打開，到「系統設定 → 隱私權與安全性」按「強制打開」允許；
   或在終端機執行 `xattr -dr com.apple.quarantine "/Applications/Zen 管理.app"`（換成放 app 的位置）。
3. 之後更新：Kobo 頁最下面的「檢查更新…」（命令列 `self-update`）。有新版時列出版本，確認後下載、比對雜湊、取代這個 app 並重新打開。

### 從原始碼打包

需要 [mise](https://mise.jdx.dev/)：

```sh
mise trust && mise install
mise run package                   # 打包成「Zen 管理.app」，裝到 ~/Applications
```

命令列版：

```sh
mise run zen -- migrate            # 預覽
mise run zen -- migrate --apply    # 執行
mise run zen -- eject
```

視窗每一頁的說明見 [docs/gui.md](docs/gui.md)，命令列的完整規則見 [docs/cli.md](docs/cli.md)。

## 備份與檔案位置

- 寫入 Kobo 前，原本的檔案先備份到 `~/.local/share/zen-management/backups/`：`db/` 是 Kobo 原廠資料庫、`catalog/` 是 Zen 的書目、
  `settings/` 是 Zen 的設定，各保留最近 20 份；`books/` 是修復 PDF、優化格式前的原檔，不會自動刪。
- 從 Kobo 移除的書與螢幕保護圖放 `~/zen-removed/<日期>/`，不會自動刪。
- `zen-management paths` 列出所有位置。
- Zen 的書與書目在 Kobo 的 `.local/share/zen/`（隱藏資料夾，Kobo 原廠書庫看不到）。

## 已知限制

- Zen 只支援 Kobo Sage（安裝 Zen 會檢查機型；PDF 最佳化、螢幕保護圖也照 Sage 的螢幕大小）。
- 演出清單要支援它的 Zen 版本才看得到（0.1.15 還沒有）。
- Zen 只讀 EPUB 與 PDF；其他格式（CBZ、TXT…）搬移時略過，TXT 用 `import` 轉成 EPUB。
- 匯入 TXT 不用另外裝工具。簡轉繁用內建的 OpenCC 字典（台灣用字與慣用詞），連續文字偶爾斷詞跟官方 OpenCC 不同（例：「小丑跳梁」會轉成「小醜跳樑」），轉完的書名與內文有錯字時要自己改。
- 書城買的書（有 DRM）不搬。
- 優化格式只做純文字的 EPUB：有圖的書（插圖、漫畫）不做，原本的排版（粗體、字型、CSS）不保留。
- PDF 最佳化或修復掃描後每頁是圖，不能選字、搜尋；修復只拉正 ±5° 以內的歪斜，也不能把太糊的掃描變回清楚的原稿；再修復一次會用電腦上備份的原檔（找不到時修復過的圖再修會變差）。
- 備份的原檔（`backups/books/`）與 `~/zen-removed/` 不會自動清，會一直變大；`books/` 是再修復時要用的原檔，確定不再修復才刪。
- 書目用第 2 版格式（文字／數字／標籤欄位），要 Kobo 上的 Zen 0.1.8 以上才讀得懂；Zen 比較舊時改書目會被拒絕，請先「安裝或更新 Zen」。
- 設定頁照 Kobo 上 Zen 附的設定說明檔列出，要 Zen 0.1.14 以上；Zen 比較舊時不能改設定，請先「安裝或更新 Zen」。Zen 新加的設定若用了這版不認得的型別，只能移除、不能改，要更新這個 app。
- Kobo 的書櫃標記刪除後，Kobo 連上網路時會把刪除同步到 Kobo 帳號。
- NickelMenu 是第三方的 Kobo 外掛（裝進 Kobo 的系統分割區），Kobo 改版後可能要等 NickelMenu 更新才能用；這個 app 裝的是固定版本（目前 v0.6.0）。

## 授權

MIT（見 [LICENSE](LICENSE)）。

視窗介面用 [Slint](https://slint.dev/) 建置，依 Slint 的 Royalty-free License 使用（app 的「Kobo」頁底部有 Slint 的標示）；
MIT 授權只涵蓋這個 repo 的程式碼，不改變 Slint 本身的授權條件。條款見 [slint.dev/terms-and-conditions](https://slint.dev/terms-and-conditions)。
