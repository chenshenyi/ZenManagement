# 本機資訊

- 進 git 的檔案（程式、文件、CLAUDE.md、rules）不寫本機的絕對路徑、使用者名稱、帳號、密鑰，或只在某台機器成立的做法。
  例外是這個工具本身的約定：Kobo 的掛載點 `/Volumes/KOBOeReader`、電腦上的 XDG 位置（`~/.local/share/zen-management/`、`~/.config/zen-management/`）、
  從 Kobo 移除的東西 `~/zen-removed/`、安裝位置 `~/Applications`，以及 Zen 在 Kobo 上的位置（`.config/zen/`、`.local/share/zen/` 等）。
- 需要本機資訊時在執行當下取得，不寫死、也不在建置時編進執行檔：例如轉檔工具執行時才在 `PATH`、Homebrew 與 mise 的 `latest` 位置找
  （`import::tools::find_tools`，mise 的資料目錄由環境變數與家目錄算出）。
- 發佈版（`mise run release`）以 `--remap-path-prefix` 把執行檔裡的 repo 與家目錄路徑換成 `.` 與 `~`；還留有本機路徑或使用者名稱時不壓縮。
- 個人的 mise 覆寫用 gitignored 的 `*.local.toml`，不改共用設定。
- commit 前的 hook 用 betterleaks 掃描密鑰（`mise run secrets:staged`，規則在 `.config/git/betterleaks.toml`；放行項目要寫理由）。
