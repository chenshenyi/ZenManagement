# 命令列

`zen-management <子命令> [--volume <掛載點>]`；`--volume` 預設 `/Volumes/KOBOeReader`，可以寫在任何位置。開發時用 `mise run zen -- <子命令>`。沒帶子命令時開視窗（見 [gui.md](gui.md)）。

有副作用的子命令沒帶 `--apply` 只印出將執行的動作；帶了才執行，成功後才印「已…」。

## 結束碼

| 碼 | 意思 |
|---|---|
| 0 | 成功 |
| 1 | 無法完成（找不到 Kobo、讀不到檔…）；Kobo 沒有變更，除非訊息另外說明 |
| 2 | 參數有誤 |
| 3 | 拒絕：寫入前的檢查沒過（上次寫入中斷的暫存檔、讀取後被改過、空間不足、書目格式較新…），Kobo 沒有變更。讀不懂的書目或設定（格式錯、版本較新、內容不一致）、Kobo 原廠資料庫有上次寫入中斷的暫存檔時，只預覽或唯讀的子命令也是 3 |
| 4 | 寫入失敗，已從備份還原 |
| 5 | 寫入失敗且還原失敗；照訊息手動還原 |

## migrate：從 Kobo 搬移

讀 Kobo 原廠資料庫（暫存複本）裡的側載書（`ContentType` 6、`ContentID` 以 `file:///mnt/onboard/` 開頭）：

- 只搬 EPUB（含 `.kepub.epub`）與 PDF；其他格式、找不到的檔列在「略過」。
- 位置：一律放在 Zen 的 `books/` 最上層，不保留 Kobo 上的資料夾（`Books/小說/甲.epub` → `books/甲.epub`）；檔名已被用掉時加「 (2)」。
- 同一本書有兩份：`Books/` 外（例如 Google Drive 下載的原檔）一本、`Books/` 裡同名（不含副檔名，`.kepub.epub` 整個算副檔名）一本時，
  用 `Books/` 的（舊版匯入時轉成 kepub 或 PDF 最佳化過的，Zen 的進度與筆跡跟著它），另一份的書名、作者、系列、書櫃補進來，
  另一份列在「略過」。作者是 `YSTYLE`（舊版用 kaf-cli 轉檔、沒帶 `-author` 時的預設值）的不算作者。
- 書的識別碼（Zen 的規則：大小＋開頭 64 KiB 的 FNV-1a）已在書目裡的略過；已在 Zen 書檔資料夾、書目沒有的只加進書目，不再複製。
- 欄位：`書名`（單一、當書名）、`作者`（標籤、小字；Kobo 的作者是一個字串，不拆）、`書櫃`（標籤、不顯示）；
  有任何一本有系列時另加 `系列`（單一、小字）與 `集數`（數字）。書目已有同名欄位但型別或單複數不合時拒絕（exit 3）。
  書名是空的時用檔名。書櫃只算沒標記刪除的。
- `--apply`：檢查空間（要複製的大小＋16MB）→ 逐本複製（暫存檔 rename、比對雜湊）→ 寫書目（`zen::storage::write`）→
  把 Kobo 所有使用者書櫃與書櫃內容標記刪除（`write_database`）。複製或寫書目失敗時刪掉這次複製的檔；
  標記書櫃失敗時書已搬好，重跑只會再標記。`--keep-shelves` 不動 Kobo 原廠資料庫。

## 書庫

改的都是 Zen 的書目（`library.json`）：在記憶體裡改、預覽；`--apply` 才經 `zen::storage::write` 寫回
（比對讀取時的雜湊、備份到 `backups/catalog/`、寫後比對）。`fields`、`set`、`set-batch` 有任何一項不合
（欄位不存在或重名、值轉不過去、沒有要改的）就整個不改，exit 3。
書的列表跟 Zen 的書庫頁一樣：書檔資料夾裡的 EPUB、PDF，書目裡有的帶各欄位的值；書被改名或搬資料夾時依識別碼對回書目。

指定書 `<書>`：完全符合路徑（相對於 `books/`）或識別碼；否則路徑或書名包含這段字（不分大小寫）而且只有一本。
同一本給兩次只算一次。找不到或符合多本時列出來，exit 2。

### fields

欄位型別：`text`（單一文字）、`number`（單一數字）、`tag`（標籤，可多個文字值）。「能不能篩選」是另外的設定，三種都可以開關。

- `fields`：依順序列出欄位（型別、怎麼顯示，不列在篩選裡的加「不篩選」）與幾本書有值。
- `fields add <名稱> [--type text|number|tag] [--show title|detail|none] [--no-filter]`：預設文字、`none`、可以篩選；
  `--no-filter` 給書名、ISBN 這種每本都不同的欄位，Zen 與書庫頁的篩選都不列（書目的 `"filter": false`）；名稱不能空白、不能重複（`rename` 的新名稱也是）。
- `fields rename <舊> <新>`：每本書的值跟著換名稱。
- `fields delete <名稱>`：每本書在這個欄位的值一起刪。
- `fields change <名稱> [--type text|number|tag] [--show …] [--filter|--no-filter] [--position N]`：
  文字改標籤保留值；標籤改文字或數字時每本書最多一個值（否則拒絕並列出書）；改數字時每個值都要是數字；
  數字改文字或標籤照顯示的寫法轉成文字；`--position` 從 1 開始。

書目（`library.json`）讀第 1 版與第 2 版、一律寫第 2 版：第 1 版的 `multiple: true`（文字或數字）讀成標籤，數字值轉成文字；
預覽會寫「書目會從第 1 版轉成第 2 版的格式。」。

最低支援版本是 Zen 0.1.14（`src/zen/support.rs`）。讀寫書庫、演出清單、設定、螢幕保護圖與 `migrate` 前檢查 `.adds/zen/VERSION`：
比較舊或沒有這個檔時拒絕（exit 3），請先用 `install` 更新 Zen；檔案在但讀不出來時是讀取失敗（exit 1）。

### books

`books [--field <欄位> --value <值>]`：依書名（第一個「當書名」而且有值的欄位，沒有時用檔名）的自然順序列出，下一行是各欄位的值
（書目還沒有的寫「（書目還沒有這本）」），最後一行「共 N 本」。`--field`、`--value` 要一起給，只列這個欄位有這個值（完全相同）的書。

### set

`set <書> <欄位> [值…] [--add|--remove]`：沒帶旗標是取代（不給值就是清空），`--add` 加上（已有的不重複）、`--remove` 拿掉；
這兩個旗標至少要給一個值（否則 exit 2）。文字值不能空白、數字欄位只收數字、文字與數字欄位最多一個值（標籤可多個）；跟原本一樣時 exit 3。
書目還沒有這本時新增一筆（加入時間是現在）。

### set-batch

`set-batch --book <書>… <欄位> [值…] [--add|--remove]`：批次編輯，`--book` 給很多次，一次改多本書的同一個欄位，規則同 `set`。
已經是這個值的書略過（預覽最後寫幾本不改）；任何一本有問題（找不到、對到多本、值不合）就整批不改、一次列出全部問題（有書對不到時 exit 2，否則 exit 3）；每本都已經是這個值時也不寫（exit 3）。
整批一次寫入書目、一份備份。

### remove

`remove <書>…`：書檔先複製到電腦的 `~/zen-removed/<日期>/books/<路徑>`（同名加「 (2)」）並比對，書目拿掉，最後刪 Kobo 上的檔與空了的資料夾。
閱讀進度與筆跡（以識別碼命名）留在 Kobo 上，同一本書再加回來時還在。複製失敗時什麼都不動；書目寫不進去時 Kobo 上的書不動；書目已拿掉、Kobo 上的檔刪不掉時列出來（Zen 會當成沒有資料的書列出）。

### repair-pdf

`repair-pdf <書>…`：修復掃描的 PDF（歪斜、模糊的樂譜或講義），只收 PDF（有一本不是就整批拒絕，exit 2）。每頁畫成長邊 2880 像素，
依暗像素的投影找出歪斜角度（±5° 內，小於 0.05° 不轉）並拉正，拉平紙色、重畫五線譜的線（見下），裁白邊（四周留 2%），縮到 Sage 螢幕大小，
最暗的 1% 對到黑、紙色（亮度第 90 百分位）對到白，再銳利化；輸出格式同「PDF 最佳化」（頁面對應記拉正前、大約的範圍）。
預覽只列出書，`--apply` 才算（每頁用所有 CPU 核心）。

五線譜：微微歪斜的掃描拉正後，譜線常變成錯開的階梯或斷線；找出等距的五條線（單獨的橫線、文字不算），沿著紙的彎曲貼合後重畫成固定粗細的線，只擦線上的碎點與殘段，音符、符桿、橫樑、譜號不擦。

拉正後也拉平紙色：每個位置的紙色取附近（約 56 像素）先最亮、再最暗、再平滑，每個像素除以紙色；
掃描邊緣的陰影、灰底與大片黑色的掃描框變白，筆畫、符頭、橫樑比這個範圍小，不受影響。
裁白邊的範圍在重畫前算，跟沒重畫時相同。

已經修復過的書（PDF 記著 `/SourceSHA256`）：在 `<資料>/zen-management/backups/books/` 底下找內容雜湊相同的原檔，
用原檔重新修復；新檔每頁的頁面對應（`/Box`）跟現在的完全相同時才用（裁切一樣，筆跡原樣搬到新識別碼），
輸出加註「從電腦上的原檔 … 重新修復」。找不到原檔或裁切不同時照舊修復現在的檔（修復過的圖再修一次會變差）。

內容換了，識別碼也換了：原檔先複製到 `<資料>/zen-management/backups/books/<日期>/<路徑>` 並比對；新識別碼的
`progress/`（頁數不變，原樣複製）與 `ink/`（每筆的點依該頁的轉動與裁切換算、粗細依裁切換算）先寫好（之前留下的先備份到電腦的書檔備份資料夾再換掉），
舊識別碼的留著（從備份放回原檔時還在）；書檔以暫存檔換上並比對，書目裡這本的識別碼換成新的（欄位與值不動）。
換檔或寫書目失敗時，已換掉的書檔從備份換回。

### rebuild-novel

`rebuild-novel [<書>…]`：照現在的切章節規則（`zen:splitter` = `2`，見 `import`）把小說重新產生成 Zen 的文字 EPUB；不給書時是書庫裡全部的 EPUB。
讀 EPUB（不壓縮或 deflate；`container.xml` → OPF 的 spine），每個 spine 項目的 `p`、`div`、`h1`～`h6`、`li`、`br`… 切成段落、照 Zen 收合，
`h1`～`h6` 記成原本的章名。略過（列在預覽裡，不算失敗）：不是 EPUB、讀不懂、有 DRM（`encryption.xml`／`rights.xml`）、
有圖（`img`／`svg`，重新產生會失去圖片）、已經是 `zen:splitter` 2 以上的 Zen 文字 EPUB。

- 舊版 Zen 文字 EPUB 自己加的章名（「開頭」「第 N 部分」）先拿掉；章名照現在的規則重找，原本的章名除非明顯是內文（太長、像句子、「第三回合」這類）也留著
  （收合後中文字之間的空白沒了，「序 雨夜」這種現在的規則認不出來）。
- 書名、語言沿用 OPF 的 `dc:title`、`dc:language`（沒有時用檔名、`zh-Hant`）；檔名不變。
- 換檔、備份、搬資料同 `repair-pdf`。閱讀進度、書籤、跳轉標記的 `{chapter, offset}`：舊位置換成全書第幾個字元，
  對到同一段在新書的位置再換回（Zen 的 `docs/epub.md` 第 7 節）；落在拿掉的章名裡時移到下一段的開頭。PDF 型的位置不動。

### marks

`marks <書>`：列出這本書在 Zen 裡的書籤與跳轉標記（`progress/<識別碼>.json` 的 `bookmarks`、`jumps`），照檔案裡的順序編號：
書籤是 `b1`、`b2`…，跳轉標記是 `j1`…（跟 Zen 書籤清單、跳轉標記清單的順序相同）。

```
《講義》
  b1　書籤　第 4 頁
  j1　跳轉「反覆」　第 5 頁 → 第 2 頁
```

- 位置：PDF 寫「第 n 頁」；EPUB 讀書檔，寫最近的章名（`h1`～`h6`，往前面的文件找）與那個位置開頭最多 14 個字的片段（`〈章名〉「片段…」`），
  讀不到書檔時寫「第 c 份文件第 o 字」。字數的算法同 `rebuild-novel`（每段多算 1 個分隔，落在分隔上算下一段的開頭）。
- `marks <書> --delete b1 --delete j2`：刪除（編號是刪之前的，同一個寫兩次只算一次）；`marks <書> --rename j1=新名稱`：替跳轉標記改名
  （去掉頭尾空白，不能空白、最多 20 個字；書籤沒有名稱）。兩個不能一起用。預設只預覽，`--apply` 才寫。編號不存在、改書籤的名稱等 exit 3。
- 只改 `bookmarks`、`jumps` 兩個陣列，其他鍵（閱讀進度、打開時間…）原樣保留；寫回經 `zen::storage::write`（寫入前比對讀取時的雜湊，
  備份在 `backups/progress/<識別碼>/`）。

## import：匯入書

`import <檔案>… [--value 欄位=值]… [--encoding auto|utf-8-sig|gb18030|big5] [--keep-simplified] [--optimize-pdf] [--repair-pdf] [--apply]`

- 收 EPUB、PDF、TXT；其他副檔名拒絕。書一律放在 Zen 的 `books/` 最上層（不分資料夾），同名時加「 (2)」。
- EPUB 原樣複製。PDF 加 `--optimize-pdf` 時裁白邊、每頁畫成 Sage 螢幕大小的 4 位元灰階圖（已最佳化過的不再做；格式見「PDF 最佳化」）；
  `--repair-pdf` 包含最佳化，另外每頁拉正、拉開對比、銳利化（同 `repair-pdf`；已最佳化過的也照樣做）。
- TXT 先轉成不帶 BOM 的 UTF-8（`--encoding auto` 依常用字判斷），預設用內建的 OpenCC 字典（s2twp，純 Rust 的 ferrous-opencc）簡轉繁（內文、檔名與書名一起轉），
  `--keep-simplified` 不轉；再轉成 Zen 的文字 EPUB（Zen 的 `docs/epub.md`，`zen:profile` = `text 1`、`zen:splitter` = `2`）：
  每行收合（跟 Zen 一樣：空白合成一個、中文字之間的拿掉、段首段尾的全形空白去掉），空行去掉、每行一段；
  不超過 40 字的這些行是章名（完整規則見 Zen 的 `docs/epub.md` 第 6 節）：「第＋數字＋章節回卷集部篇話幕折則冊」（`【第一章】`、`正文 第一章` 這類有裝飾或前綴的也算，
  「第三回合」「第二部分」「第一節課」不算）、「卷一」「上卷」、序章／楔子／後記等詞、`Chapter 3`／`chapter three`／`Ch.3`／`Prologue`；
  「一、標題」「1. Title」「（一）」「001」這種編號式的，整本至少 3 個、大多連號、至少是前面那種的兩倍時才算；
  有「。」或以「，；、…」結尾的行像句子，不算；但「第164章你小子挺有心機啊。」這種編號接著前一章的算。
  行中間黏著下一章的「第N章…」（txt 少了換行）時從那裡切開。第一個章名前的文字是「開頭」一章，
  整本沒有章名時每 10 個小檔算一章（「第 1 部分」…）；每章切成約 8KB 的小檔，全部不壓縮，OPF 記每個小檔的字數。
  寫好後讀回來檢查（ZIP 都是 stored、只有 `<h1>`／`<p>`、字數對得上、目錄指到每章第一個小檔），不合就不匯入。
  書名是放進 Kobo 的檔名，語言 `zh-Hant`（`--keep-simplified` 時 `zh`）；作者不寫進 EPUB（交給自訂欄位）。
- `--value 欄位=值` 可重複，每本書都寫；欄位要先存在，值照 `set` 的規則檢查（數字、單一值），不合就整批不做。
- 內容相同（識別碼相同）而且書檔還在的略過；書目裡有、書檔不見的可以匯回來，沿用原本的欄位值。空間不夠（要複製的大小＋16MB）時 exit 3；書檔以暫存檔換上並比對，
  任何一本失敗就刪掉這次複製的；全部複製完才寫書目，書目寫不進去時也刪掉。Zen 下次開書庫就看得到，不用重新連線。

### PDF 最佳化

每頁一張 4 位元灰階圖（FlateDecode）。名稱沿用舊版，讓以前最佳化過的檔也認得；改格式要升 `/Version`。

- 目錄（Catalog）的 `/KoboManagement`：`/Version 1`、`/SourceSHA256`（原檔的 SHA-256，十六進位小寫）、`/SourcePages`（原檔頁數）。
- 每頁的 `/KoboManagementSource`：`/Page`（原檔的頁碼，從 0 起算）、`/Box [x0 y0 x1 y1]`（原頁的顯示座標，點，左上為原點、向下為正，
  已套用 `/Rotate` 與 `CropBox`）。輸出頁的 `MediaBox` 是 `[0 0 寬 高]`，所以輸出頁的 (u, v) 對到原頁的 (x0 + u, y0 + v)。

## screensaver：螢幕保護圖

`screensaver`（列出）、`screensaver add <圖>… [--apply]`、`screensaver remove <Kobo 上的檔名>… [--apply]`

- 圖放在 Kobo 上 Zen 的 `.local/share/zen/screensaver/`；Zen 每次休眠依時間挑一張、等比例放進畫面，沒有圖時畫「Zen 休眠中」。
  列出時跟 Zen 一樣只算 PNG、JPEG，以「.」開頭的（macOS 的 `._` 檔）略過。
- `add`：只收 `.png`、`.jpg`、`.jpeg`（內容看檔頭）。每張在電腦上轉好：灰階（透明的部分貼在白底）、比 1440×1920 大的等比例縮小（每格取平均）、
  寫成 8 位元灰階 PNG，檔名是原本的檔名換成 `.png`，已有同名時加「 (2)」，不覆蓋。全部轉好（有讀不了的圖時整批不做）、
  空間夠（要複製的大小＋16MB，不夠 exit 3）才複製；複製同 `import`，任何一張失敗就刪掉這次複製的。
- `remove`：先複製到電腦的 `~/zen-removed/<日期>/screensaver/`（同名加「 (2)」）並比對，全部成功才刪 Kobo 上的檔。

## settings：Zen 的設定

改的是 Kobo 上的 `.config/zen/settings.toml`（Zen 自己也寫這個檔；USB 連線時 Zen 沒在跑，兩邊不會同時寫）。
哪些鍵、型別、範圍與預設照 Kobo 上 Zen 附的 `.adds/zen/settings-schema.toml`，分區、說明與每個值的文字照 `.adds/zen/settings-layout.toml`
（格式見 Zen 的 `docs/formats.md`），這裡不寫死：Zen 加了設定，只要型別是這裡認得的就能列出、修改，不必更新 Zen Management。
舊版 Zen 沒有 schema 時 `settings` 拒絕（exit 3），先用 `install-zen` 更新 Zen；只缺 layout 時照型別列在「其他」並附上說明。

- `settings`：依 layout 分區（【閱讀排版】…）列出鍵、目前的值（沒寫的標「預設」）與說明；schema 有、layout 沒列的鍵放在最後的【其他】。
  不認得的鍵另外列出，原樣保留。
- `settings set 鍵=值…`：照 schema 的型別與範圍檢查（Zen 讀到型別不對的檔會整個改用預設值）。
  - `float` 寫成浮點數（Zen 是 f32，`50` 也寫成 `50.0`），`integer` 要是整數；`bool` 也收 on／off、yes／no、開／關；`choice` 只收 `choices` 裡的值；`text` 原樣。
  - `list`（例如 `tabs`）：依序列出值或 layout 的文字（例如 `目錄、翻轉` 或 `contents,flip`；不重複、至少一個、不超過 `max-items`，逗號、頓號或空白分隔）。
  - 上層不是表格時（舊版的 `sort = "recent"`）換成表格。
- `settings reset 鍵…`：拿掉值，讓 Zen 用預設值；空了的表格一起拿掉。全都本來就是預設值時 exit 3。
  `settings` 列出的不認得的鍵也可以用 `reset` 移除（只能移除，`set` 不收不認得的鍵）；設定檔裡沒有的鍵是用法錯誤（exit 2）。
- schema 裡型別這版不認得的鍵（Zen 較新）：算不認得的鍵，只列出原始值、可以 `reset`，`set` 是用法錯誤（exit 2），訊息說要更新 Zen Management。
- schema 的 `managed` 列的表格（書庫的篩選 `[filter]`，每個欄位勾選多個值；含舊版的 `field`／`value`）由 Zen 管、只在 Zen 上勾選：
  這裡不列、不改，也不算不認得的鍵（`reset` 不收），寫回時原樣保留。
- 寫回經 `zen::storage::write`（備份在 `backups/settings/`）；檔案格式錯時拒絕改寫（exit 3）。
- schema、layout 的 `version` 比這版認得的新時拒絕（schema）或照型別列出（layout），說明要更新 Zen Management。

## install-zen：安裝或更新 Zen

`install-zen [--from <發佈檔>]`：預設用系統的 `curl` 下載 Zen 最新的 GitHub release 附的 `zen-dist.tar.gz`
（`https://github.com/chenshenyi/Zen/releases/latest/download/zen-dist.tar.gz`；Zen 的 `mise run release` 產生，檔名固定），
先下載同一處附的 `zen-dist.tar.gz.sha256`（shasum 格式，網址是壓縮檔網址加 `.sha256`），SHA-256 相符才用
`tar` 解開到暫存目錄，用完刪掉。環境變數 `ZEN_RELEASE_URL` 可以換網址（測試用，`file://` 也可以）。
下載不到（壓縮檔或 `.sha256`）時 exit 1、訊息是「下載不到最新的 Zen」；`.sha256` 格式不對或雜湊不符時 exit 1、訊息說跟發佈附的 SHA-256 不符。
`--from` 用 Zen repo `mise run build` 產生的 `target/zen-dist`（`zen/` 與 `nm/zen`），開發時測本機建置用（視窗沒有這個選項）。
.app 不帶 Zen。

- 預覽依序寫出來源（「最新的 release（版本 commit）」或指定的資料夾）、Kobo 上的版本、要裝的版本、
  要新增或更新的檔，最後一行是 NickelMenu 的狀態或要做的事。
- 只裝在 Kobo Sage（`.kobo/version` 第 6 欄結尾是 `383`）；否則 exit 3。
- 沒有 NickelMenu（沒有 `.adds/nm/doc`，它是 NickelMenu 的 `KoboRoot.tgz` 解出來的；Zen 的 `.adds/nm/zen` 不算）時一起放它的安裝檔，
  做法同 `install-nickelmenu`。Zen 的檔裝好、NickelMenu 失敗時，錯誤訊息後面註明 Zen 已裝好。
- `zen/` 的檔複製到 `.adds/zen/`、`nm/zen` 複製到 `.adds/nm/zen`；跟 Kobo 上相同的檔不複製。只新增或覆蓋，不刪 Kobo 上任何東西；
  Zen 的設定、書庫、進度與筆跡在 XDG 的資料夾，不受影響。空間不夠（要複製的大小＋4MB）時 exit 3。
- 每個檔走暫存檔 rename、寫後比對；`VERSION`（「版本 commit」）最後寫，中途失敗時 Kobo 上的版本號還是舊的，重新安裝即可。

## install-nickelmenu：安裝 NickelMenu

用 `curl` 下載 NickelMenu 官方 release 固定版本（`nickelmenu::VERSION`，目前 v0.6.0）的 `KoboRoot.tgz`，SHA-256 跟程式裡記的相同才放進
Kobo 的 `.kobo/KoboRoot.tgz`（暫存檔 rename、寫後比對，失敗時刪掉，不留不完整的安裝檔）。退出 USB 後 Kobo 自己解開、裝進系統分割區並重新開機。
不管 Kobo 上看起來有沒有裝都放（韌體更新後 Zen 的按鈕不見時用）。

- `.kobo/KoboRoot.tgz` 已經是同一個檔（等退出 USB 安裝）：預覽寫「不需要動作」、不提示 `--apply`，加了也什麼都不做；是別的檔（其他還沒裝的更新）：不覆蓋，exit 3。
- 下載不到、內容不符：exit 1，Kobo 上不留檔。
- 換 NickelMenu 版本時連 `SHA256` 一起換（`shasum -a 256 KoboRoot.tgz`）。

## clean：清理 macOS 的殘留

刪掉 `._*`、`.DS_Store`、`.Trashes` 的內容、`.Spotlight-V100`、Kobo 原廠資料庫旁空的 `-wal`（與 `-shm`），並建立 `.metadata_never_index`、`.fseventsd/no_log`。
掃描之後 Kobo 重新連線過就拒絕（exit 3）。

## eject：退出 Kobo

對 Kobo 的掛載點執行 `diskutil eject`（不強制）。有上次寫入中斷留下的暫存檔（`*.kobo-writing`，在 Kobo 原廠資料庫旁或 Zen 的資料夾裡）時
拒絕（exit 3），`--ignore-interrupted` 照樣退出；`--volume` 底下沒有 `.kobo` 或不是外接、可卸除磁碟時也拒絕。

## paths

列出電腦上（備份、移除的檔案）與 Kobo 上（Zen 的設定、書目、書檔、螢幕保護圖、程式）的位置。

## self-update：更新這個 app

不需要 Kobo（不看 `--volume`）。最新版本看 `https://github.com/chenshenyi/ZenManagement/releases/latest` 的轉址（`Location` 的 `/tag/vX.Y.Z`），
不用 GitHub API；跟這個執行檔的版本比（三段數字，讀不懂的版本算不新）。查不到（沒有網路、還沒有 release）時 exit 1。

- 預覽列出目前的版本、最新的版本與要取代的 .app。已是最新版時寫「不需要動作」，不提示 `--apply`。
- 有新版但執行檔不在 .app 裡（`mise run zen`、`cargo run`）時拒絕（exit 3），沒有變更。
- `--apply`：下載那個版本的 `Zen-Management-macos-arm64.zip` 與 `.zip.sha256`，雜湊檔缺少、讀不懂或不符時不更新（exit 1）；
  用 `ditto -x -k` 解到 .app 旁邊的暫存資料夾，確認是「Zen 管理.app」、`Info.plist` 的版本是預期的，再把目前的 .app 改名成 `<名稱>.old`、
  新的 rename 到原位，成功後才刪舊的。換不上時把舊的換回（exit 4）；換回也失敗時 exit 5，訊息寫舊版在哪裡。
- 命令列版不會自己重開；視窗的「檢查更新…」換上後用 `open -n` 開新版並結束目前的。
- 測試用：環境變數 `ZEN_MANAGEMENT_RELEASE_URL` 換掉 release 的位置（可以是 `file://`：底下 `latest` 是指向 `tag/vX.Y.Z` 的連結，
  `download/vX.Y.Z/` 放 zip 與雜湊檔）。

## setlist（演出清單）

寫 Zen 的 `setlist.json`（格式見 Zen 的 `docs/formats.md`）。沒有子命令時列出場次、節與曲目。場次、節與曲目的編號從 1 開始；
沒帶 `--apply` 只預覽改完的整份清單。需要支援演出清單的 Zen 版本。

每場只有一個沒有名稱的節時寫第 1 版格式（Zen 0.1.16 讀得到）；有分節時寫第 2 版，Kobo 上的 Zen 要 0.1.17 以上，否則拒絕（exit 3）。

| 子命令 | 做什麼 |
|---|---|
| `concert-add <名稱>`、`concert-rename <場次> <名稱>` | 新增場次、改名 |
| `concert-remove <場次>`、`concert-move <場次> --position <n>` | 刪除場次、調整順序 |
| `section-add <場次> [名稱]`、`section-rename <場次> <節> <名稱>` | 新增節（名稱可省略）、改名（空字串是沒有名稱） |
| `section-remove <場次> <節>`、`section-move <場次> <節> --position <n>` | 刪除節（最後一節不能刪）、調整順序 |
| `add <場次> [--section <節>] --book <書>…` | 加到那一節最後面（書用路徑、識別碼或書名找，同 `set`） |
| `remove <場次> <第幾首> [--section <節>]` | 拿掉（不動書檔） |
| `move <場次> <第幾首> [--section <節>] --position <n>` 或 `--to-section <節> [--position <n>]` | 調整曲序，或移到另一節（沒給位置是最後面） |

書被改名或換過內容（`repair-pdf`、`rebuild-novel`）後，清單依識別碼或路徑對回去；移除的書留在清單裡標「找不到書檔」
（Zen 不列），加回來就接上。
