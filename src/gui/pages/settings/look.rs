//! 設定頁每個鍵的呈現：放在哪一區、短名稱與說明、用哪種控制項。選項跟 Zen 的「顯示調整」「燈光調整」一致
//! （Zen 的 `data::settings` 的 `FONT_SIZES` 等），裝置上與這裡選得到的值相同；值不在選項裡時另外列出「目前的值」。

/// 設定頁的區塊：標題與說明
pub const SECTIONS: [(&str, &str); 6] = [
    ("閱讀排版", "只影響 EPUB。在 Zen 閱讀時「顯示調整」改的也是這幾個。"),
    ("螢幕", "PDF 與 EPUB 都適用。"),
    ("前光", "在 Zen 閱讀時「燈光調整」改的也是這幾個。"),
    ("手寫", "PDF 的手寫模式。"),
    ("書庫", "Zen 首頁書的排列順序。"),
    ("電源", ""),
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Control {
    Switch,
    /// 選項：(存的值, 顯示的文字)
    Select(&'static [(&'static str, &'static str)]),
    /// 加減鈕：每次加減多少、單位
    Stepper {
        step: f64,
        unit: &'static str,
    },
    /// 書庫的自訂欄位
    Fields,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub key: &'static str,
    /// `SECTIONS` 的第幾個
    pub section: usize,
    pub label: &'static str,
    pub help: &'static str,
    pub control: Control,
}

const FONT_SIZES: [(&str, &str); 7] = [
    ("32", "32 px"),
    ("36", "36 px"),
    ("40", "40 px"),
    ("44", "44 px"),
    ("50", "50 px"),
    ("56", "56 px"),
    ("64", "64 px"),
];
const LINE_HEIGHTS: [(&str, &str); 6] =
    [("1.2", "1.2 倍"), ("1.4", "1.4 倍"), ("1.6", "1.6 倍"), ("1.8", "1.8 倍"), ("2", "2 倍"), ("2.4", "2.4 倍")];
const PARAGRAPH_SPACINGS: [(&str, &str); 6] =
    [("0", "無"), ("0.25", "¼ 字"), ("0.5", "½ 字"), ("0.75", "¾ 字"), ("1", "1 字"), ("1.5", "1.5 字")];
const MARGINS: [(&str, &str); 6] =
    [("40", "40 px"), ("60", "60 px"), ("80", "80 px"), ("100", "100 px"), ("130", "130 px"), ("160", "160 px")];
const REFRESH_EVERY: [(&str, &str); 5] =
    [("0", "不自動重刷"), ("4", "每 4 頁"), ("8", "每 8 頁"), ("12", "每 12 頁"), ("20", "每 20 頁")];
const ROTATIONS: [(&str, &str); 4] =
    [("0", "直式"), ("1", "橫式（順時針轉 90°）"), ("2", "直式，上下顛倒"), ("3", "橫式（逆時針轉 90°）")];
const PEN_WIDTHS: [(&str, &str); 5] =
    [("2", "2 px（細）"), ("3", "3 px"), ("4", "4 px"), ("6", "6 px"), ("9", "9 px（粗）")];
const SORTS: [(&str, &str); 4] =
    [("recent", "最近讀的"), ("added", "加入的時間"), ("file", "檔名"), ("field", "自訂欄位")];
const SLEEP_AFTER: [(&str, &str); 7] = [
    ("0", "不自動休眠"),
    ("3", "3 分鐘"),
    ("5", "5 分鐘"),
    ("10", "10 分鐘"),
    ("15", "15 分鐘"),
    ("30", "30 分鐘"),
    ("60", "1 小時"),
];
const LIGHT_OFF_AFTER: [(&str, &str); 6] =
    [("0", "不關"), ("1", "1 分鐘"), ("2", "2 分鐘"), ("3", "3 分鐘"), ("5", "5 分鐘"), ("10", "10 分鐘")];

const POWER_OFF_AFTER: [(&str, &str); 7] = [
    ("0", "不關機"),
    ("6", "6 小時"),
    ("12", "12 小時"),
    ("24", "1 天"),
    ("48", "2 天"),
    ("72", "3 天"),
    ("168", "1 週"),
];

/// 設定頁依這個順序列出（分頁列的按鈕另外一區）
pub const LOOKS: [Look; 18] = [
    Look {
        key: "font-size", section: 0, label: "字級", help: "內文的字有多大", control: Control::Select(&FONT_SIZES)
    },
    Look {
        key: "line-height",
        section: 0,
        label: "行高",
        help: "自動換行時，行與行的距離（字級的倍數）",
        control: Control::Select(&LINE_HEIGHTS),
    },
    Look {
        key: "paragraph-spacing",
        section: 0,
        label: "段距",
        help: "換行符（段落）之後另外空的距離，跟行高分開",
        control: Control::Select(&PARAGRAPH_SPACINGS),
    },
    Look {
        key: "vertical",
        section: 0,
        label: "直排",
        help: "EPUB 由上往下、由右往左排，點左邊、往右滑是下一頁",
        control: Control::Switch,
    },
    Look {
        key: "margin", section: 0, label: "留白", help: "頁面四周空多少", control: Control::Select(&MARGINS)
    },
    Look {
        key: "rotation",
        section: 1,
        label: "螢幕方向",
        help: "閱讀時也能用「旋轉」「翻轉」改",
        control: Control::Select(&ROTATIONS),
    },
    Look {
        key: "full-refresh-every",
        section: 1,
        label: "全畫面重刷",
        help: "翻幾頁閃一次黑白，清掉殘影",
        control: Control::Select(&REFRESH_EVERY),
    },
    Look { key: "light.on", section: 2, label: "前光", help: "Zen 啟動時前光開著", control: Control::Switch },
    Look {
        key: "light.brightness",
        section: 2,
        label: "亮度",
        help: "0～100",
        control: Control::Stepper { step: 5.0, unit: "%" },
    },
    Look {
        key: "light.warmth",
        section: 2,
        label: "色溫",
        help: "0 最冷（偏藍）～10 最暖（偏橘）",
        control: Control::Stepper { step: 1.0, unit: "" },
    },
    Look { key: "pen-width", section: 3, label: "筆的粗細", help: "", control: Control::Select(&PEN_WIDTHS) },
    Look { key: "sort.by", section: 4, label: "排序", help: "", control: Control::Select(&SORTS) },
    Look {
        key: "sort.field",
        section: 4,
        label: "排序用的欄位",
        help: "排序選「自訂欄位」時依這個欄位",
        control: Control::Fields,
    },
    Look { key: "sort.descending", section: 4, label: "反向排序", help: "", control: Control::Switch },
    Look {
        key: "sleep-after",
        section: 5,
        label: "自動休眠",
        help: "多久沒操作就休眠",
        control: Control::Select(&SLEEP_AFTER),
    },
    Look {
        key: "light-off-after",
        section: 5,
        label: "先關前光",
        help: "多久沒操作先關前光，一碰就開回來；比自動休眠長就不會關",
        control: Control::Select(&LIGHT_OFF_AFTER),
    },
    Look {
        key: "power-off-after",
        section: 5,
        label: "自動關機",
        help: "休眠後一直沒人叫醒就關機，按住電源鍵開機",
        control: Control::Select(&POWER_OFF_AFTER),
    },
    Look {
        key: "power-saving",
        section: 5,
        label: "省電模式",
        help: "閱讀時不預先準備下一頁、下一章，翻頁可能慢一點；Zen 主選單也能切換",
        control: Control::Switch,
    },
];

/// 數字相同就算同一個選項（設定檔裡可能寫 `44.0`）
#[must_use]
pub fn same_value(left: &str, right: &str) -> bool {
    match (left.parse::<f64>(), right.parse::<f64>()) {
        (Ok(left), Ok(right)) => (left - right).abs() < 1e-6,
        _ => left == right,
    }
}

/// 加減後的值寫成文字：整數不帶小數點
#[must_use]
pub fn number_text(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    let text = format!("{rounded:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zen::settings::{KEYS, Kind};

    #[test]
    fn every_key_except_the_tab_list_has_a_look() {
        for key in KEYS.iter().filter(|key| !matches!(key.kind, Kind::List { .. })) {
            assert!(LOOKS.iter().any(|look| look.key == key.name), "{} 沒有呈現方式", key.name);
        }
        assert!(LOOKS.iter().all(|look| look.section < SECTIONS.len()));
    }

    #[test]
    fn values_compare_as_numbers_and_steps_print_short() {
        assert!(same_value("44.0", "44"));
        assert!(!same_value("recent", "added"));
        assert_eq!(number_text(35.0), "35");
        assert_eq!(number_text(0.1 + 0.2), "0.3");
    }
}
