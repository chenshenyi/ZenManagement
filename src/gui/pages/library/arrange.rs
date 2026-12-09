//! 書庫頁的排序與篩選：只做選單的輸入與顯示，排序、篩選本身在 `library::order`（跟 Zen 同樣的規則）。

use std::rc::Rc;

use crate::gui::pages::{model, strings};
use crate::gui::shell::{Gui, State};
use crate::gui::ui::{AppState, FilterChip, FilterGroup, FilterOption};
use crate::library::order::{self, SortBy};

/// 把排序與篩選的狀態放進畫面
pub fn show(state: &State, globals: &AppState<'_>) {
    let Some(session) = &state.session else {
        globals.set_sort_choices(strings(Vec::new()));
        globals.set_filter_groups(model(Vec::new()));
        globals.set_filter_chips(model(Vec::new()));
        return;
    };
    let choices = order::sort_choices(session);
    globals.set_sort_choices(strings(choices.iter().map(|choice| choice.label().to_owned())));
    let index = choices.iter().position(|choice| *choice == state.sort.by).unwrap_or_default();
    globals.set_sort_index(i32::try_from(index).unwrap_or_default());
    globals.set_sort_descending(state.sort.descending);
    let groups: Vec<FilterGroup> = session
        .catalog
        .fields
        .iter()
        .filter(|field| field.filter)
        .map(|field| {
            let options: Vec<FilterOption> = order::values_of(session, &field.name)
                .into_iter()
                .map(|(value, count)| FilterOption {
                    on: state.filter.has(&field.name, &value),
                    text: order::value_label(&value).into(),
                    value: value.into(),
                    count: i32::try_from(count).unwrap_or(i32::MAX),
                })
                .collect();
            let chosen = options.iter().filter(|option| option.on).count();
            FilterGroup {
                field: field.name.as_str().into(),
                open: chosen > 0 || state.filter_open.contains(&field.name),
                chosen: i32::try_from(chosen).unwrap_or(i32::MAX),
                options: model(options),
            }
        })
        .filter(|group| slint::Model::row_count(&group.options) > 0)
        .collect();
    globals.set_filter_groups(model(groups));
    let chips: Vec<FilterChip> = state
        .filter
        .chosen()
        .map(|(field, values)| FilterChip {
            field: field.into(),
            text: format!("{field}：{}", values.into_iter().map(order::value_label).collect::<Vec<_>>().join("、"))
                .into(),
        })
        .collect();
    globals.set_filter_chips(model(chips));
}

/// 選了排序方式（`sort_choices` 的第幾個）
pub fn choose_sort(gui: &Rc<Gui>, index: i32) {
    {
        let mut state = gui.state.borrow_mut();
        let Some(session) = &state.session else { return };
        let chosen = usize::try_from(index).ok().and_then(|index| order::sort_choices(session).into_iter().nth(index));
        state.sort.by = chosen.unwrap_or(SortBy::Title);
    }
    super::refresh(gui);
}

pub fn reverse(gui: &Rc<Gui>) {
    {
        let mut state = gui.state.borrow_mut();
        state.sort.descending = !state.sort.descending;
    }
    super::refresh(gui);
}

pub fn toggle_value(gui: &Rc<Gui>, field: &str, value: &str) {
    gui.state.borrow_mut().filter.toggle(field, value);
    super::refresh(gui);
}

/// 展開或收起篩選選單裡的一個欄位
pub fn toggle_group(gui: &Rc<Gui>, field: &str) {
    {
        let mut state = gui.state.borrow_mut();
        if !state.filter_open.remove(field) {
            state.filter_open.insert(field.to_owned());
        }
    }
    super::refresh(gui);
}

pub fn clear_field(gui: &Rc<Gui>, field: &str) {
    gui.state.borrow_mut().filter.clear_field(field);
    super::refresh(gui);
}

pub fn clear(gui: &Rc<Gui>) {
    gui.state.borrow_mut().filter.clear();
    super::refresh(gui);
}

/// 重新讀取後：欄位改名或刪掉時拿掉篩選條件，排序的欄位不在了就回到書名
pub fn forget_missing(state: &mut State) {
    let State { session, sort, filter, .. } = state;
    let Some(session) = session else { return };
    filter.retain_fields(session);
    if !order::sort_choices(session).contains(&sort.by) {
        sort.by = SortBy::Title;
    }
}
