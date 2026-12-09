//! Kobo 頁：安裝 Zen、搬移、清理、檔案位置、檢查更新；還有導覽列的退出。

use std::fs;
use std::process::Command;
use std::rc::Rc;
use std::sync::Arc;

use rfd::FileDialog;

use super::model;
use crate::actions::{self, Report, eject_kobo, eject_warning, locations};
use crate::gui::shell::{After, Gui, Work};
use crate::gui::ui::{DialogKind, InfoRow};
use crate::paths::Local;
use crate::problem::Problem;
use crate::update::{self, CURRENT_VERSION, bundle};
use crate::zen::install::{bundled_dist, dist_version, installed_version};
use crate::zen::nickelmenu;
use crate::zen::release::{self, Source};

const UNKNOWN: &str = "（不知道）";
const INSTALL_TITLE: &str = "安裝 Zen";

pub fn refresh(gui: &Rc<Gui>) {
    let volume = gui.volume();
    let globals = gui.globals();
    let connected = volume.join(".kobo").is_dir();
    let installed = if connected {
        installed_version(&volume).unwrap_or_else(|| "（沒有）".to_owned())
    } else {
        UNKNOWN.to_owned()
    };
    let dist = bundled_dist();
    let bundled = dist.as_deref().map_or_else(
        || "（沒有帶 Zen，用 mise run package 打包的 app 才有）".to_owned(),
        |dist| dist_version(dist).unwrap_or_else(|| UNKNOWN.to_owned()),
    );
    globals.set_zen_installed(installed.into());
    let menu = if connected { nickelmenu::describe(nickelmenu::state(&volume)) } else { UNKNOWN.to_owned() };
    globals.set_nickel_menu(menu.into());
    globals.set_zen_bundled(bundled.into());
    globals.set_has_bundled(dist.is_some());
    let rows: Vec<InfoRow> = locations(&volume)
        .unwrap_or_default()
        .into_iter()
        .map(|(label, value)| InfoRow { label: label.into(), value: value.into() })
        .collect();
    globals.set_locations(model(rows));
    globals.set_app_version(CURRENT_VERSION.into());
}

/// 照選的來源準備發佈檔（下載在背景做；選資料夾時先開選擇視窗），再預覽、確認後安裝
pub fn install(gui: &Rc<Gui>) {
    let source = match gui.globals().get_zen_source() {
        1 => Source::Bundled,
        2 => {
            let Some(folder) = FileDialog::new().set_title("選 Zen 的發佈檔資料夾（target/zen-dist）").pick_folder()
            else {
                return;
            };
            Source::Folder(folder)
        }
        // 下載不到時改用 app 內建的（CLI 的預設不改用）
        _ => Source::Latest { fallback: true },
    };
    if matches!(source, Source::Latest { .. }) {
        gui.show(DialogKind::Busy, "下載最新的 Zen…", &[]);
    }
    let volume = gui.volume();
    gui.spawn(
        move || release::prepare(source),
        move |gui, prepared| match prepared {
            Ok(zen) => {
                let zen = Arc::new(zen);
                gui.propose(
                    INSTALL_TITLE,
                    "安裝",
                    false,
                    Arc::new(move |apply| actions::install_zen(&volume, &zen, apply)),
                );
            }
            Err(problem) => gui.show_error(INSTALL_TITLE, problem.message()),
        },
    );
}

/// 重新放 `NickelMenu` 的安裝檔（確認後才下載）
pub fn install_nickel_menu(gui: &Rc<Gui>) {
    let volume = gui.volume();
    gui.propose("安裝 NickelMenu", "安裝", false, Arc::new(move |apply| actions::install_nickel_menu(&volume, apply)));
}

pub fn migrate(gui: &Rc<Gui>) {
    let volume = gui.volume();
    let delete_shelves = !gui.globals().get_keep_shelves();
    gui.propose(
        "從 Kobo 原廠書庫搬移",
        "搬移",
        false,
        Arc::new(move |apply| actions::migrate(&volume, delete_shelves, apply)),
    );
}

pub fn clean(gui: &Rc<Gui>) {
    let volume = gui.volume();
    gui.propose("清理", "清理", true, Arc::new(move |apply| actions::clean(&volume, apply)));
}

/// 退出：上次寫入中斷留下檔案時先問
pub fn eject(gui: &Rc<Gui>) {
    let volume = gui.volume();
    match eject_warning(&volume) {
        None => gui.execute("退出 Kobo".to_owned(), Arc::new(move |_| eject_kobo(&volume)), None),
        Some(mut lines) => {
            lines.push("確定要照樣退出？".to_owned());
            let work: Work =
                Arc::new(move |apply| if apply { eject_kobo(&volume) } else { Ok(Report::preview(lines.clone())) });
            gui.propose("退出 Kobo", "照樣退出", true, work);
        }
    }
}

/// 在背景查最新的版本，再預覽、確認後更新這個 app；換上新版後重新打開並結束目前的
pub fn check_update(gui: &Rc<Gui>) {
    const TITLE: &str = "更新 Zen 管理";
    gui.show(DialogKind::Busy, "檢查更新…", &[]);
    gui.spawn(update::check, move |gui, checked| match checked {
        Ok(latest) => {
            let latest = Arc::new(latest);
            let relaunch: After = Box::new(|restarted| match bundle::current().map(|app| bundle::relaunch(&app)) {
                Some(Ok(())) => slint::quit_event_loop().unwrap_or_default(),
                Some(Err(problem)) => restarted.show_error(TITLE, problem.message()),
                None => {}
            });
            gui.propose_then(
                TITLE,
                "更新並重新打開",
                false,
                Arc::new(move |apply| actions::update::self_update(&latest, apply)),
                Some(relaunch),
            );
        }
        Err(problem) => gui.show_error(TITLE, problem.message()),
    });
}

pub fn open_backups(gui: &Rc<Gui>) {
    let result = Local::from_environment().and_then(|local| {
        fs::create_dir_all(&local.backups).map_err(|error| Problem::Fatal(error.to_string()))?;
        Command::new("open").arg(&local.backups).status().map_err(|error| Problem::Fatal(error.to_string()))?;
        Ok(())
    });
    if let Err(problem) = result {
        gui.show(DialogKind::Error, "打不開備份資料夾", &[problem.message().to_owned()]);
    }
}
