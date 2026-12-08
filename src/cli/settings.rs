//! settings：列出或修改 Zen 的設定（`.config/zen/settings.toml`）。

use std::path::Path;

use clap::{Args, Subcommand};

use super::library::Apply;
use super::{APPLY_HINT, Volume, print_lines};
use crate::device::database::EJECT_NOTICE;
use crate::paths::{Local, display};
use crate::problem::{Outcome, Problem};
use crate::zen::layout::Layout;
use crate::zen::settings::{KEYS, Settings, key, parse, shown};

#[derive(Debug, Args)]
pub struct SettingsArgs {
    #[command(flatten)]
    volume: Volume,
    #[command(subcommand)]
    action: Option<SettingsAction>,
}

#[derive(Debug, Subcommand)]
enum SettingsAction {
    /// 設定值：鍵=值（例：font-size=50 light.brightness=40）
    Set {
        #[arg(required = true)]
        pairs: Vec<String>,
        #[command(flatten)]
        apply: Apply,
    },
    /// 拿掉設定的值，讓 Zen 用預設值
    Reset {
        #[arg(required = true)]
        keys: Vec<String>,
        #[command(flatten)]
        apply: Apply,
    },
}

fn open(volume: &Path) -> Outcome<(Layout, Settings)> {
    if !volume.join(".kobo").is_dir() {
        return Err(Problem::Fatal(format!("找不到 Kobo（{}），請確認已用 USB 連線並掛載。", volume.display())));
    }
    let layout = Layout::of(volume);
    let settings = Settings::load(&layout)?;
    Ok((layout, settings))
}

pub fn run(args: &SettingsArgs) -> Outcome {
    let volume = args.volume.volume.as_path();
    match &args.action {
        None => list(volume),
        Some(SettingsAction::Set { pairs, apply }) => change(volume, apply.apply, |settings| {
            let mut lines = Vec::new();
            for pair in pairs {
                let (name, raw) =
                    pair.split_once('=').ok_or_else(|| Problem::Usage(format!("要寫成 鍵=值：{pair}")))?;
                let key = key(name.trim()).map_err(Problem::Usage)?;
                let value = parse(key, raw).map_err(Problem::Usage)?;
                let before = settings.get(key.name).map_or_else(|| format!("（預設 {}）", key.default_shown()), shown);
                lines.push(format!("{} {before} → {}", key.name, shown(&value)));
                settings.set(key.name, value);
            }
            Ok(lines)
        }),
        Some(SettingsAction::Reset { keys, apply }) => change(volume, apply.apply, |settings| {
            let mut lines = Vec::new();
            for name in keys {
                let key = key(name).map_err(Problem::Usage)?;
                let before = settings.get(key.name).map(shown);
                if settings.reset(key.name) {
                    lines.push(format!(
                        "{} {} → （預設 {}）",
                        key.name,
                        before.unwrap_or_default(),
                        key.default_shown()
                    ));
                }
            }
            if lines.is_empty() {
                return Err(Problem::Refused("這些設定本來就是預設值；沒有變更。".to_owned()));
            }
            Ok(lines)
        }),
    }
}

fn list(volume: &Path) -> Outcome {
    let (layout, settings) = open(volume)?;
    let mut lines: Vec<String> = KEYS
        .iter()
        .map(|key| {
            let value = settings.get(key.name).map_or_else(|| format!("{}（預設）", key.default_shown()), shown);
            format!("{} = {value}　{}", key.name, key.label)
        })
        .collect();
    let unknown: Vec<String> = settings
        .table
        .iter()
        .flat_map(|(name, value)| {
            value.as_table().map_or_else(
                || vec![name.clone()],
                |inner| inner.keys().map(|child| format!("{name}.{child}")).collect(),
            )
        })
        .filter(|name| key(name).is_err())
        .collect();
    if !unknown.is_empty() {
        lines.push(format!("不認得的鍵（原樣保留）：{}", unknown.join("、")));
    }
    lines.push(format!("設定檔：{}", layout.settings().display()));
    print_lines(&lines);
    Ok(())
}

fn change(volume: &Path, apply: bool, edit: impl FnOnce(&mut Settings) -> Outcome<Vec<String>>) -> Outcome {
    let (layout, mut settings) = open(volume)?;
    let mut lines = edit(&mut settings)?;
    if !apply {
        lines.push(APPLY_HINT.to_owned());
        print_lines(&lines);
        return Ok(());
    }
    let backup = settings.store(&layout, &Local::from_environment()?)?;
    lines.push("Zen 的設定已更新（下次啟動 Zen 時生效）。".to_owned());
    lines.extend(backup.map(|backup| format!("已備份設定 → {}", display(&backup))));
    lines.push(EJECT_NOTICE.to_owned());
    print_lines(&lines);
    Ok(())
}
