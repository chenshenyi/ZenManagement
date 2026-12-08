//! 給人看的大小與磁碟容量。

/// 磁碟容量（位元組）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskUsage {
    pub total: u64,
    pub used: u64,
    pub free: u64,
}

const SIZE_STEP: f64 = 1024.0;
const SMALLER_UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
const LARGEST_UNIT: &str = "TB";

/// 約略大小：「12MB」、「1.5TB」
pub fn format_size(size: u64) -> String {
    #[expect(clippy::cast_precision_loss, clippy::as_conversions, reason = "顯示用的約略大小")]
    let mut value = size as f64;
    for unit in SMALLER_UNITS {
        if value < SIZE_STEP {
            return format!("{value:.0}{unit}");
        }
        value /= SIZE_STEP;
    }
    format!("{value:.1}{LARGEST_UNIT}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_pick_a_readable_unit() {
        assert_eq!(format_size(512), "512B");
        assert_eq!(format_size(3 * 1024 * 1024), "3MB");
    }
}
