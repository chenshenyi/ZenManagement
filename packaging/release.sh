#!/bin/sh
# 發佈到 GitHub：packaging/package.sh release 壓好 .app，產生 .sha256，建立 v<Cargo.toml 的版本> 的 release。
# 檔名固定：app 的「檢查更新」（zen-management self-update）從 releases/latest 的轉址取得最新版本，
# 再下載那個 release 的 Zen-Management-macos-arm64.zip 與 .zip.sha256，比對不符就不更新。
# 要先 commit、push 到 origin/master；同一個版本只發佈一次（再發佈先升 Cargo.toml 的 version）。
set -eu
cd "$(dirname "$0")/.."

if [ -n "$(git status --porcelain)" ]; then
    echo "release：有還沒 commit 的改動" >&2
    exit 1
fi
git fetch --quiet origin master
if [ "$(git rev-parse HEAD)" != "$(git rev-parse origin/master)" ]; then
    echo "release：HEAD 跟 origin/master 不同，先 push 到 master" >&2
    exit 1
fi
pkgid="$(cargo pkgid --quiet)"
version="${pkgid##*[#@]}"
tag="v$version"
if gh release view "$tag" >/dev/null 2>&1; then
    echo "release：$tag 已經發佈過；先升 Cargo.toml 的 version" >&2
    exit 1
fi

packaging/package.sh release
name=Zen-Management-macos-arm64.zip
# 「雜湊  檔名」（shasum 的格式），檔名不帶路徑
(cd target/release && shasum -a 256 "$name" >"$name.sha256")
gh release create "$tag" "target/release/$name" "target/release/$name.sha256" --target "$(git rev-parse HEAD)" \
    --title "Zen 管理 ${version}" \
    --notes "Apple 晶片 Mac 用的 Zen 管理 ${version}。第一次安裝：下載 ${name}、解開後把「Zen 管理.app」放進「應用程式」；已經裝了的，在 app 的「檢查更新…」更新。"
echo "release：已發佈 $tag"
