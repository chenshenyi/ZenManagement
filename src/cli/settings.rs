//! settings：列出或修改 Zen 的設定（`.config/zen/settings.toml`）。

use std::path::Path;

use clap::{Args, Subcommand};

use super::library::Apply;
use super::{Volume, print_lines, print_report};
use crate::actions::settings::{change, open};
use crate::problem::{Outcome, Problem};
use crate::zen::settings::{KEYS, key};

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

pub fn run(args: &SettingsArgs) -> Outcome {
    let volume = args.volume.volume.as_path();
    match &args.action {
        None => list(volume),
        Some(SettingsAction::Set { pairs, apply }) => {
            let changes = pairs
                .iter()
                .map(|pair| {
                    let (name, raw) =
                        pair.split_once('=').ok_or_else(|| Problem::Usage(format!("要寫成 鍵=值：{pair}")))?;
                    Ok((name.trim().to_owned(), Some(raw.to_owned())))
                })
                .collect::<Outcome<Vec<_>>>()?;
            print_report(change(volume, &changes, apply.apply))
        }
        Some(SettingsAction::Reset { keys, apply }) => {
            let changes: Vec<_> = keys.iter().map(|name| (name.clone(), None)).collect();
            print_report(change(volume, &changes, apply.apply))
        }
    }
}

fn list(volume: &Path) -> Outcome {
    let (layout, settings) = open(volume)?;
    let mut lines: Vec<String> = KEYS
        .iter()
        .map(|key| {
            let value = settings
                .get(key.name)
                .map_or_else(|| format!("{}（預設）", key.default_shown()), |value| key.show(value));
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
