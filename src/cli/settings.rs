//! settings：列出或修改 Zen 的設定（`.config/zen/settings.toml`）。

use std::path::Path;

use clap::{Args, Subcommand};

use super::library::Apply;
use super::{Volume, print_lines, print_report};
use crate::actions::settings::{change, open};
use crate::problem::{Outcome, Problem};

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
    let mut lines: Vec<String> = Vec::new();
    for group in settings.groups() {
        lines.push(format!("【{}】", group.title));
        for (key, item) in group.entries {
            let value = settings
                .get(&key.name)
                .map_or_else(|| format!("{}（預設）", settings.default_shown(key)), |value| settings.show(key, value));
            let label = item.map_or_else(String::new, |item| {
                if item.help.is_empty() { item.label.clone() } else { format!("{}：{}", item.label, item.help) }
            });
            lines.push(format!("{} = {value}　{label}", key.name));
        }
    }
    let unknown: Vec<String> = settings.unknown().into_iter().map(|(name, _)| name).collect();
    if !unknown.is_empty() {
        lines.push(format!("不認得的鍵（原樣保留）：{}", unknown.join("、")));
    }
    lines.extend(settings.look_note);
    lines.push(format!("設定檔：{}", layout.settings().display()));
    print_lines(&lines);
    Ok(())
}
