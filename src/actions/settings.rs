//! Zen 設定的動作：改值、回到預設。

use std::path::Path;

use super::{Report, finish, require_kobo};
use crate::paths::Local;
use crate::problem::{Outcome, Problem};
use crate::zen::layout::Layout;
use crate::zen::settings::Settings;
use crate::zen::settings::schema::Key;
use crate::zen::support;

/// 讀 Kobo 上的 Zen 設定
pub fn open(volume: &Path) -> Outcome<(Layout, Settings)> {
    require_kobo(volume)?;
    support::check(volume)?;
    let layout = Layout::of(volume);
    let settings = Settings::load(&layout)?;
    Ok((layout, settings))
}

/// 一次改多個設定：`changes` 是 (鍵, 值)，值是 `None` 時回到預設
pub fn change(volume: &Path, changes: &[(String, Option<String>)], apply: bool) -> Outcome<Report> {
    let (layout, mut settings) = open(volume)?;
    let mut lines = Vec::new();
    let unknown = settings.unknown();
    for (name, raw) in changes {
        let name = name.trim();
        let key: Key = match (settings.key(name), raw) {
            (Ok(key), _) => key.clone(),
            // 不認得的鍵（含型別不認得的）只能移除（`settings` 另外列出的那些），不能設定
            (Err(problem), None) => {
                let (_, value) = unknown.iter().find(|(unknown, _)| unknown == name).ok_or(Problem::Usage(problem))?;
                settings.reset(name);
                lines.push(format!("{name} {value} → （移除，不認得的鍵）"));
                continue;
            }
            (Err(problem), Some(_)) => return Err(Problem::Usage(problem)),
        };
        let before = settings
            .get(&key.name)
            .map_or_else(|| format!("（預設 {}）", settings.default_shown(&key)), |value| settings.show(&key, value));
        match raw {
            Some(raw) => {
                let value = settings.parse(&key, raw).map_err(Problem::Usage)?;
                lines.push(format!("{} {before} → {}", key.name, settings.show(&key, &value)));
                settings.set(&key.name, value);
            }
            None => {
                if settings.reset(&key.name) {
                    lines.push(format!("{} {before} → （預設 {}）", key.name, settings.default_shown(&key)));
                }
            }
        }
    }
    if lines.is_empty() {
        return Err(Problem::Refused("這些設定本來就是預設值；沒有變更。".to_owned()));
    }
    if !apply {
        return Ok(Report::preview(lines));
    }
    let backup = settings.store(&layout, &Local::from_environment()?)?;
    Ok(finish(lines, "Zen 的設定已更新（下次啟動 Zen 時生效）。", backup.as_deref(), "設定"))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::zen::settings::tests::install_samples;
    use crate::zen::support::{MIN_ZEN, install_zen};

    #[test]
    fn unknown_keys_can_only_be_removed() {
        let directory = tempfile::tempdir().unwrap();
        fs::create_dir_all(directory.path().join(".kobo")).unwrap();
        let layout = Layout::of(directory.path());
        install_samples(&layout);
        install_zen(directory.path(), MIN_ZEN);
        fs::create_dir_all(&layout.config).unwrap();
        fs::write(
            layout.settings(),
            "future-key = 1\n\n[light]\nschedule = [\"x\"]\n\n[future]\ncolor = \"red\"\n\n[filter]\nauthor = [\"y\"]\n",
        )
        .unwrap();
        let remove = |name: &str| change(directory.path(), &[(name.to_owned(), None)], false);
        let preview = remove("light.schedule").unwrap();
        assert_eq!(preview.lines, vec!["light.schedule [\"x\"] → （移除，不認得的鍵）".to_owned()]);
        assert!(remove("future-key").unwrap().pending);
        assert!(remove("future.color").unwrap().pending, "型別不認得的也能移除");
        let color = change(directory.path(), &[("future.color".to_owned(), Some("blue".to_owned()))], false);
        assert!(matches!(color, Err(Problem::Usage(ref reason)) if reason.contains("reset")), "{color:?}");
        for name in ["nothing", "filter.author", "filter"] {
            let refused = remove(name).unwrap_err();
            assert!(matches!(refused, Problem::Usage(ref reason) if reason.contains(name)), "{name}：{refused:?}");
        }
        let set = change(directory.path(), &[("future-key".to_owned(), Some("2".to_owned()))], false);
        assert!(matches!(set, Err(Problem::Usage(_))), "不認得的鍵不能設定：{set:?}");
    }
}
