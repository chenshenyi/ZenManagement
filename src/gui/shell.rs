//! 視窗的狀態與共用動作：讀 Kobo、對話框、先預覽再確認執行、背景工作。

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fmt;
use std::mem;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use slint::{ComponentHandle, SharedString};

use super::pages;
use super::ui::{AppState, AppWindow, DialogKind};
use crate::actions::Report;
use crate::actions::settings::open as open_settings;
use crate::library::Session;
use crate::library::order::{Filter, Sort};
use crate::problem::Outcome;
use crate::zen::settings::Settings;

/// 先預覽（false）、確認後執行（true）的動作；跟命令列呼叫同一個函式
pub type Work = Arc<dyn Fn(bool) -> Outcome<Report> + Send + Sync>;

type Finished = Box<dyn FnOnce(&Rc<Gui>) + Send>;

/// 執行成功後要做的事（例如清空匯入清單）；留在 UI 執行緒
pub type After = Box<dyn FnOnce(&Rc<Gui>)>;

/// 等確認的動作
struct Pending {
    title: String,
    work: Work,
    after: Option<After>,
}

#[derive(Debug, Default)]
pub struct State {
    pub volume: PathBuf,
    pub session: Option<Session>,
    pub settings: Option<Settings>,
    /// 讀不到書庫或設定的原因
    pub problem: Option<String>,
    /// 選到的書（識別碼）
    pub selected: Option<String>,
    pub checked: BTreeSet<String>,
    pub search: String,
    /// 書庫的排序與篩選（跟 Zen 一樣）
    pub sort: Sort,
    pub filter: Filter,
    /// 篩選選單裡展開的欄位
    pub filter_open: BTreeSet<String>,
    pub import_files: Vec<PathBuf>,
    pub setlist: pages::setlist::Draft,
    pub busy: bool,
}

pub struct Gui {
    pub app: AppWindow,
    pub state: RefCell<State>,
    pending: RefCell<Option<Pending>>,
    /// 執行中的動作成功後要做的事（一次只跑一個動作，執行時有「處理中」擋住）
    running_after: RefCell<Option<After>>,
    finished: Arc<Mutex<Vec<Finished>>>,
}

impl fmt::Debug for Gui {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Gui").field("state", &self.state).finish_non_exhaustive()
    }
}

impl Gui {
    pub fn new(app: AppWindow, volume: PathBuf) -> Rc<Self> {
        Rc::new(Self {
            app,
            state: RefCell::new(State { volume, ..State::default() }),
            pending: RefCell::new(None),
            running_after: RefCell::new(None),
            finished: Arc::new(Mutex::new(Vec::new())),
        })
    }

    pub fn globals(&self) -> AppState<'_> {
        self.app.global::<AppState<'_>>()
    }

    pub fn volume(&self) -> PathBuf {
        self.state.borrow().volume.clone()
    }

    /// 重新讀 Kobo 上的書庫與設定，更新每一頁
    pub fn reload(self: &Rc<Self>) {
        let volume = self.volume();
        let session = Session::open(&volume);
        let settings = open_settings(&volume).map(|(_, settings)| settings);
        {
            let mut state = self.state.borrow_mut();
            state.problem =
                session.as_ref().err().or_else(|| settings.as_ref().err()).map(|problem| problem.message().to_owned());
            state.session = session.ok();
            state.settings = settings.ok();
            let ids: BTreeSet<String> =
                state.session.iter().flat_map(|opened| opened.files.iter().map(|(_, id)| id.clone())).collect();
            state.checked.retain(|id| ids.contains(id));
            if state.selected.as_ref().is_some_and(|id| !ids.contains(id)) {
                state.selected = None;
            }
            pages::library::arrange::forget_missing(&mut state);
        }
        pages::reload_all(self);
    }

    /// 顯示結果或錯誤
    pub fn show(&self, kind: DialogKind, title: &str, lines: &[String]) {
        let globals = self.globals();
        globals.set_dialog_title(title.into());
        globals.set_dialog_text(lines.join("\n").into());
        globals.set_dialog(kind);
    }

    pub fn show_error(&self, title: &str, message: &str) {
        self.show(DialogKind::Error, title, &[message.to_owned()]);
    }

    /// 背景正在讀寫時不開始另一個寫入（含退出 Kobo）：兩個寫入共用暫存檔、後者會照舊內容寫
    fn refuse_while_busy(&self, title: &str) -> bool {
        let busy = self.state.borrow().busy;
        if busy {
            self.show(DialogKind::Result, title, &["上一個動作還沒做完，請稍候再試。".to_owned()]);
        }
        busy
    }

    /// 先預覽：沒有東西可做時直接顯示結果，否則問要不要執行
    pub fn propose(self: &Rc<Self>, title: &str, confirm: &str, danger: bool, work: Work) {
        self.propose_then(title, confirm, danger, work, None);
    }

    pub fn propose_then(self: &Rc<Self>, title: &str, confirm: &str, danger: bool, work: Work, after: Option<After>) {
        if self.refuse_while_busy(title) {
            return;
        }
        match work(false) {
            Err(problem) => self.show_error(title, problem.message()),
            Ok(report) if !report.pending => self.show(DialogKind::Result, title, &report.lines),
            Ok(report) => {
                let globals = self.globals();
                globals.set_dialog_confirm(SharedString::from(confirm));
                globals.set_dialog_danger(danger);
                self.show(DialogKind::Confirm, title, &report.lines);
                *self.pending.borrow_mut() = Some(Pending { title: title.to_owned(), work, after });
            }
        }
    }

    /// 按了確認：在背景執行，完成後顯示結果並重新讀取
    pub fn accept(self: &Rc<Self>) {
        let Some(Pending { title, work, after }) = self.pending.borrow_mut().take() else {
            return;
        };
        self.execute(title, work, after);
    }

    /// 執行（不預覽）：在背景跑，完成後顯示結果並重新讀取
    pub fn execute(self: &Rc<Self>, title: String, work: Work, after: Option<After>) {
        if self.refuse_while_busy(&title) {
            return;
        }
        self.show(DialogKind::Busy, &format!("{title}…"), &[]);
        *self.running_after.borrow_mut() = after;
        self.spawn(
            move || work(true),
            move |gui, result| {
                let then_after = gui.running_after.borrow_mut().take();
                match result {
                    Ok(report) => {
                        gui.show(DialogKind::Result, &format!("{title}：完成"), &report.lines);
                        if let Some(then_after) = then_after {
                            then_after(gui);
                        }
                    }
                    Err(problem) => gui.show_error(&format!("{title}：沒有完成"), problem.message()),
                }
                gui.reload();
            },
        );
    }

    pub fn dismiss(&self) {
        self.pending.borrow_mut().take();
        self.globals().set_dialog(DialogKind::None);
    }

    /// 在背景執行緒跑 work，完成後回到 UI 執行緒執行 then
    pub fn spawn<R: Send + 'static>(
        self: &Rc<Self>,
        work: impl FnOnce() -> R + Send + 'static,
        then: impl FnOnce(&Rc<Self>, R) + Send + 'static,
    ) {
        self.state.borrow_mut().busy = true;
        let finished = Arc::clone(&self.finished);
        let app = self.app.as_weak();
        thread::spawn(move || {
            let result = work();
            finished
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(Box::new(move |gui: &Rc<Self>| then(gui, result)));
            // 視窗已關閉時沒有事件迴圈可回，結果就不需要了
            app.upgrade_in_event_loop(|app| app.global::<AppState<'_>>().invoke_background_finished())
                .unwrap_or_default();
        });
    }

    pub fn background_finished(self: &Rc<Self>) {
        self.state.borrow_mut().busy = false;
        let tasks: Vec<Finished> = mem::take(&mut *self.finished.lock().unwrap_or_else(PoisonError::into_inner));
        for task in tasks {
            task(self);
        }
    }
}
