//! 把量到的線套進五線譜：估出整頁的譜線間距，用「五條等距的線」去對量到的線，
//! 再沿著譜表一段一段（`SEGMENT`）找五條線一起的上下偏移（掃描的紙可能微微彎），平滑後當成每一欄的位置。
//! 只量到三條、其他兩條只剩點點的譜表，靠五條線一起對位也找得回來；音符的連結線、橫樑不會剛好等距排成五條。

use core::cmp::Ordering;
use core::ops::Range;

use super::{Line, Page, to_f64, to_index};

/// 一個譜表幾條線
const STAFF_LINES: usize = 5;
/// 至少對上幾條量到的線才算譜表
const MIN_MATCHED: usize = 3;
/// 量到的線離五線譜的位置多遠內算對上（間距的比例）
const MATCH_TOLERANCE: f64 = 0.25;
/// 間距差多少比例內算同一種間距
const SPACING_TOLERANCE: f64 = 0.12;
/// 譜線間距至少／最多是線粗的幾倍
const MIN_SPACING: f64 = 3.0;
const MAX_SPACING: f64 = 30.0;
/// 每個譜表的間距在整頁間距的 ±這個比例內找
const SPACING_SEARCH: f64 = 0.15;
/// 間距找幾步
const STEPS: usize = 60;
/// 沿譜表每段幾欄找一次偏移
const SEGMENT: usize = 48;
/// 每段的偏移最多是間距的幾倍
const MAX_OFFSET: f64 = 0.3;
/// 每條線自己的偏移最多是間距的幾倍
const MAX_OWN_OFFSET: f64 = 0.2;
/// 每條線自己的偏移平滑時前後各看幾段（貼著掃描的線走，擦白的範圍才能窄，不會擦到旁邊的連結線）
const OWN_SMOOTHING: usize = 1;
/// 偏移平滑時前後各看幾段
const SMOOTHING: usize = 4;
/// 一條線在整個譜表範圍至少這麼多比例的欄有細的橫向暗像素才畫（沒有時是真的沒有線）
const MIN_EVIDENCE: f64 = 0.15;

/// 一個譜表
pub struct Staff {
    /// 第一條線在 `middle` 欄的中心
    top: f64,
    spacing: f64,
    slope: f64,
    middle: f64,
    pub thickness: usize,
    pub left: usize,
    pub right: usize,
    /// 每段五條線一起的上下偏移
    offsets: Vec<f64>,
    /// 每條線自己每段再多的偏移（掃描的線距不完全相等）
    own: Vec<Vec<f64>>,
    /// 要畫的線（0 是最上面）
    pub lines: Vec<usize>,
}

impl Staff {
    pub const fn spacing(&self) -> f64 {
        self.spacing
    }

    /// 第 `line` 條線在 `x` 欄的中心
    pub fn center(&self, line: usize, x: usize) -> f64 {
        let position = (to_f64(x.saturating_sub(self.left)) / to_f64(SEGMENT) - 0.5).max(0.0);
        let index = to_index(position.floor(), usize::MAX);
        let fraction = position - position.floor();
        let empty = Vec::new();
        let own = self.own.get(line).unwrap_or(&empty);
        let at = |values: &Vec<f64>, segment: usize| {
            values.get(segment).or_else(|| values.last()).copied().unwrap_or_default()
        };
        let both = |segment: usize| at(&self.offsets, segment) + at(own, segment);
        let offset = (both(index + 1) - both(index)).mul_add(fraction, both(index));
        let base = self.spacing.mul_add(to_f64(line), self.top);
        self.slope.mul_add(to_f64(x) - self.middle, base) + offset
    }
}

fn median<T: Copy + PartialOrd>(mut values: Vec<T>) -> Option<T> {
    values.sort_by(|first, second| first.partial_cmp(second).unwrap_or(Ordering::Equal));
    values.get(values.len().div_euclid(2)).copied()
}

/// 整頁最常見的相鄰線間距
fn page_spacing(centers: &[f64], thickness: f64) -> Option<f64> {
    let gaps: Vec<f64> = centers
        .windows(2)
        .filter_map(|pair| Some(pair.get(1)? - pair.first()?))
        .filter(|gap| *gap >= MIN_SPACING * thickness && *gap <= MAX_SPACING * thickness)
        .collect();
    // 中間缺一條線時間距是兩倍：也算進來
    let near = |gap: f64| {
        gaps.iter().copied().filter_map(move |other| {
            [1.0, 2.0]
                .into_iter()
                .find(|times| (other - gap * times).abs() <= gap * SPACING_TOLERANCE)
                .map(|times| other / times)
        })
    };
    let best = gaps.iter().copied().max_by_key(|gap| near(*gap).count())?;
    let close: Vec<f64> = near(best).collect();
    (close.len() >= 2).then(|| close.iter().sum::<f64>() / to_f64(close.len()))
}

/// 五線譜第一條線在 `top` 時，對上的量到的線：(第幾條線, 量到的線的索引)
fn matches(centers: &[f64], used: &[bool], top: f64, spacing: f64) -> Vec<(usize, usize)> {
    (0..STAFF_LINES)
        .filter_map(|line| {
            let expected = spacing.mul_add(to_f64(line), top);
            centers
                .iter()
                .enumerate()
                .filter(|(index, center)| {
                    !used.get(*index).copied().unwrap_or(true)
                        && (*center - expected).abs() <= spacing * MATCH_TOLERANCE
                })
                .min_by(|first, second| {
                    (first.1 - expected).abs().partial_cmp(&(second.1 - expected).abs()).unwrap_or(Ordering::Equal)
                })
                .map(|(index, _)| (line, index))
        })
        .collect()
}

/// 細的橫向暗像素：`thin` 在 `center` 上下 `half` 內的欄數（`left..=right`）
fn evidence(
    thin: &[bool],
    width: usize,
    height: usize,
    rows: impl Fn(usize) -> f64,
    half: f64,
    (left, right): (usize, usize),
) -> usize {
    (left..=right)
        .filter(|x| {
            let center = rows(*x);
            let top = to_index(center - half, height - 1);
            let bottom = to_index(center + half, height - 1);
            (top..=bottom).any(|y| thin.get(y * width + x).copied().unwrap_or_default())
        })
        .count()
}

/// `rows(x)` 上下 `half` 內細的橫向暗像素數（`left..=right`）：越靠近線的中心越多
fn ink(
    thin: &[bool],
    (width, height): (usize, usize),
    rows: impl Fn(usize) -> f64,
    half: f64,
    (left, right): (usize, usize),
) -> usize {
    (left..=right)
        .map(|x| {
            let center = rows(x);
            let top = to_index(center - half, height - 1);
            let bottom = to_index(center + half, height - 1);
            (top..=bottom).filter(|y| thin.get(y * width + x).copied().unwrap_or_default()).count()
        })
        .sum()
}

/// 用量到的線與細的橫向暗像素找出譜表
pub fn staves(page: &Page<'_>, lines: &[Line], thin: &[bool]) -> Vec<Staff> {
    let middle = to_f64(page.width) / 2.0;
    let centers: Vec<f64> = lines.iter().map(|line| line.slope.mul_add(middle, line.center)).collect();
    let Some(thickness) = median(lines.iter().map(|line| line.thickness).collect()) else { return Vec::new() };
    let Some(spacing) = page_spacing(&centers, to_f64(thickness)) else { return Vec::new() };
    let half = to_f64(thickness) / 2.0 + 1.0;
    let mut used = vec![false; lines.len()];
    let mut found = Vec::new();
    loop {
        // 每條還沒用的線當成第 0～4 條，取對上最多條的
        let best = (0..lines.len())
            .filter(|index| !used.get(*index).copied().unwrap_or(true))
            .flat_map(|index| (0..STAFF_LINES).map(move |line| (index, line)))
            .filter_map(|(index, line)| Some(spacing.mul_add(-to_f64(line), *centers.get(index)?)))
            .map(|top| (top, matches(&centers, &used, top, spacing)))
            .max_by_key(|(_, matched)| matched.len());
        let Some((_, matched)) = best.filter(|(_, matched)| matched.len() >= MIN_MATCHED) else { break };
        for (_, index) in &matched {
            if let Some(cell) = used.get_mut(*index) {
                *cell = true;
            }
        }
        let Some(staff) = fit(page, lines, &centers, &matched, (spacing, half, thin)) else { continue };
        // 譜表範圍內的線都算用過（連結線、斷掉的線不會再湊成另一個譜表）；跟找過的譜表重疊時不要
        let (top, bottom) = (staff.top - staff.spacing / 2.0, staff.spacing.mul_add(4.5, staff.top));
        for (index, center) in centers.iter().enumerate() {
            if *center >= top
                && *center <= bottom
                && let Some(cell) = used.get_mut(index)
            {
                *cell = true;
            }
        }
        if found.iter().all(|other: &Staff| other.top > bottom || other.spacing.mul_add(4.5, other.top) < top) {
            found.push(staff);
        }
    }
    found
}

/// 沿著斜率 `slope` 把細的橫向暗像素投影到列上：`profile[r]` 是 `first + r` 列（在 `middle` 欄的高度）蓋到的欄數
fn profile(
    thin: &[bool],
    (width, height): (usize, usize),
    slope: f64,
    middle: f64,
    (first, rows): (usize, usize),
    (left, right): (usize, usize),
) -> Vec<usize> {
    let mut counts = vec![0; rows];
    for x in left..=right {
        let shift = slope * (to_f64(x) - middle);
        for (row, count) in counts.iter_mut().enumerate() {
            let y = to_index(to_f64(first + row) + shift, height - 1);
            if thin.get(y * width + x).copied().unwrap_or_default() {
                *count += 1;
            }
        }
    }
    counts
}

/// 投影上五條等距的線蓋到最多的位置（第一條線的列）與間距
fn template(counts: &[usize], first: usize, spacing: f64) -> (f64, f64) {
    let rows = counts.len().max(1);
    // 位置是小數：投影先以 1:2:1 平滑（峰在線的中心），再線性內插
    let widened: Vec<f64> = (0..rows)
        .map(|row| {
            let at = |other: usize| to_f64(counts.get(other).copied().unwrap_or_default());
            let (above, below) = (at(row.saturating_sub(1)), at((row + 1).min(rows - 1)));
            at(row).mul_add(2.0, above + below) / 4.0
        })
        .collect();
    let at = |row: f64| -> f64 {
        if row < 0.0 || row > to_f64(rows - 1) {
            return 0.0;
        }
        let low = to_index(row.floor(), rows - 1);
        let high = (low + 1).min(rows - 1);
        let (below, above) =
            (widened.get(low).copied().unwrap_or_default(), widened.get(high).copied().unwrap_or_default());
        (above - below).mul_add(row - row.floor(), below)
    };
    let mut best = (0.0, to_f64(first), spacing);
    for spacing_step in 0..=STEPS {
        let candidate =
            spacing * (to_f64(spacing_step) / to_f64(STEPS)).mul_add(2.0 * SPACING_SEARCH, 1.0 - SPACING_SEARCH);
        // 每 1/4 列試一次
        let positions =
            to_index(candidate.mul_add(-to_f64(STAFF_LINES - 1), to_f64(rows - 1)).max(0.0) * 4.0, usize::MAX);
        for quarter in 0..=positions {
            let top = to_f64(quarter) / 4.0;
            let total: f64 = (0..STAFF_LINES).map(|slot| at(candidate.mul_add(to_f64(slot), top))).sum();
            if total > best.0 {
                best = (total, to_f64(first) + top, candidate);
            }
        }
    }
    (best.1, best.2)
}

/// 對上的線 → 譜表：沿譜表投影後，找五條等距的線（位置與間距）蓋到最多的地方，再找每段的偏移
fn fit(
    page: &Page<'_>,
    lines: &[Line],
    centers: &[f64],
    matched: &[(usize, usize)],
    (spacing, half, thin): (f64, f64, &[bool]),
) -> Option<Staff> {
    let (width, height) = (page.width, page.height);
    let members: Vec<&Line> = matched.iter().filter_map(|(_, index)| lines.get(*index)).collect();
    let slope = median(members.iter().map(|line| line.slope).collect())?;
    let thickness = median(members.iter().map(|line| line.thickness).collect())?.max(1);
    let left = median(members.iter().map(|line| line.left).collect())?;
    let right = median(members.iter().map(|line| line.right).collect())?;
    let middle = to_f64(width) / 2.0;
    let (position, index) = *matched.first()?;
    let guess = spacing.mul_add(-to_f64(position), *centers.get(index)?);
    // 投影的範圍：猜的五線譜上下各多兩格半
    let first = to_index(spacing.mul_add(-2.5, guess), height - 1);
    let rows = to_index(spacing * 9.0, height - 1 - first);
    let counts = profile(thin, (width, height), slope, middle, (first, rows), (left, right));
    let (top, staff_spacing) = template(&counts, first, spacing);
    let mut staff = Staff {
        top,
        spacing: staff_spacing,
        slope,
        middle,
        thickness,
        left,
        right,
        offsets: Vec::new(),
        own: Vec::new(),
        lines: Vec::new(),
    };
    staff.offsets = offsets(&staff, (thin, width, height), half, (0..STAFF_LINES, MAX_OFFSET, SMOOTHING));
    staff.own = (0..STAFF_LINES)
        .map(|line| offsets(&staff, (thin, width, height), half, (line..line + 1, MAX_OWN_OFFSET, OWN_SMOOTHING)))
        .collect();
    let span = to_f64(right + 1 - left);
    staff.lines = (0..STAFF_LINES)
        .filter(|slot| {
            to_f64(evidence(thin, width, height, |x| staff.center(*slot, x), half, (left, right)))
                >= span * MIN_EVIDENCE
        })
        .collect();
    Some(staff)
}

/// 每段 `lines` 這幾條線一起的上下偏移（細的橫向暗像素最多的位置，最多間距的 `ratio` 倍），前後平滑
fn offsets(
    staff: &Staff,
    (thin, width, height): (&[bool], usize, usize),
    half: f64,
    (lines, ratio, smoothing): (Range<usize>, f64, usize),
) -> Vec<f64> {
    let limit = staff.spacing * ratio;
    let steps = to_index(limit * 2.0, usize::MAX);
    let mut raw: Vec<(f64, usize)> = Vec::new();
    let mut start = staff.left;
    while start <= staff.right {
        let end = (start + SEGMENT - 1).min(staff.right);
        let best = (0..=steps * 2)
            .map(|step| to_f64(step) / 2.0 - limit)
            .map(|offset| {
                let total: usize = lines
                    .clone()
                    .map(|line| {
                        ink(thin, (width, height), |x| staff.center(line, x) + offset, half / 2.0, (start, end))
                    })
                    .sum();
                (offset, total)
            })
            .max_by(|first, second| {
                first
                    .1
                    .cmp(&second.1)
                    .then_with(|| second.0.abs().partial_cmp(&first.0.abs()).unwrap_or(Ordering::Equal))
            });
        raw.push(best.unwrap_or((0.0, 0)));
        start = end + 1;
    }
    (0..raw.len())
        .map(|index| {
            let window =
                raw.get(index.saturating_sub(smoothing)..(index + smoothing + 1).min(raw.len())).unwrap_or_default();
            let weight: usize = window.iter().map(|(_, total)| *total).sum();
            if weight == 0 {
                0.0
            } else {
                window.iter().map(|(offset, total)| offset * to_f64(*total)).sum::<f64>() / to_f64(weight)
            }
        })
        .collect()
}
