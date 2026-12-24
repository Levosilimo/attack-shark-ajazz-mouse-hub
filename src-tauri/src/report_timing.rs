use serde::Serialize;

pub const HISTOGRAM_BUCKET_US: u64 = 50;
pub const HISTOGRAM_BUCKETS: usize = 61;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IntervalStats {
    pub min: f64,
    pub median: f64,
    pub p95: f64,
    pub p99: f64,
    pub p99_9: f64,
    pub max: f64,
    pub mean: f64,
    pub stdev: f64,
}

impl Default for IntervalStats {
    fn default() -> Self {
        Self {
            min: 0.0,
            median: 0.0,
            p95: 0.0,
            p99: 0.0,
            p99_9: 0.0,
            max: 0.0,
            mean: 0.0,
            stdev: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReportTiming {
    pub supported: bool,
    pub duration_ms: u64,
    pub reports: u64,
    pub average_hz: f64,
    pub interval_us: IntervalStats,
    pub gaps_gt_1ms: u64,
    pub gaps_gt_2ms: u64,
    pub gaps_gt_5ms: u64,
    pub gaps_gt_8ms: u64,
    pub gaps_gt_10ms: u64,
    pub gaps_gt_16ms: u64,
    pub foreground_ratio: f64,
    pub rim_input_reports: u64,
    pub rim_inputsink_reports: u64,
    pub ignored_reports: u64,
    pub histogram: Vec<u32>,
    pub device_name: Option<String>,
    pub warning: Option<String>,
    pub log_path: Option<String>,
    pub detail_path: Option<String>,
}

#[derive(Debug, Default)]
pub struct Accumulator {
    intervals_us: Vec<f64>,
    device_name: Option<String>,
    rim_input_reports: u64,
    rim_inputsink_reports: u64,
    ignored_reports: u64,
}

impl Accumulator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_interval_us(&mut self, interval_us: f64) {
        if interval_us.is_finite() && interval_us >= 0.0 {
            self.intervals_us.push(interval_us);
        }
    }

    pub fn set_device_name(&mut self, name: Option<String>) {
        if self.device_name.is_none() {
            self.device_name = name;
        }
    }

    pub fn note_rim_code(&mut self, code: usize) {
        match code {
            0 => self.rim_input_reports = self.rim_input_reports.saturating_add(1),
            1 => self.rim_inputsink_reports = self.rim_inputsink_reports.saturating_add(1),
            _ => {}
        }
    }

    pub fn note_ignored(&mut self) {
        self.ignored_reports = self.ignored_reports.saturating_add(1);
    }

    #[cfg(test)]
    pub fn finish(self, reports: u64, duration_ms: u64) -> ReportTiming {
        self.finish_with_intervals(reports, duration_ms, 1.0).0
    }

    pub fn finish_with_intervals(
        self,
        reports: u64,
        duration_ms: u64,
        foreground_ratio: f64,
    ) -> (ReportTiming, Vec<f64>) {
        let stats = stats(&self.intervals_us);
        let average_hz = if stats.mean > 0.0 { 1_000_000.0 / stats.mean } else { 0.0 };
        let gaps_gt_1ms = count_above(&self.intervals_us, 1_000.0);
        let gaps_gt_2ms = count_above(&self.intervals_us, 2_000.0);
        let gaps_gt_5ms = count_above(&self.intervals_us, 5_000.0);
        let gaps_gt_8ms = count_above(&self.intervals_us, 8_000.0);
        let gaps_gt_10ms = count_above(&self.intervals_us, 10_000.0);
        let gaps_gt_16ms = count_above(&self.intervals_us, 16_000.0);
        let mut histogram = vec![0u32; HISTOGRAM_BUCKETS];
        for &interval in &self.intervals_us {
            let bucket = histogram_bucket(interval);
            histogram[bucket] += 1;
        }
        let warning = if reports == 0 {
            Some("no mouse reports captured".into())
        } else if reports < 20 {
            Some("too few mouse reports captured".into())
        } else {
            None
        };
        let intervals = self.intervals_us;
        let timing = ReportTiming {
            supported: true,
            duration_ms,
            reports,
            average_hz,
            interval_us: stats,
            gaps_gt_1ms,
            gaps_gt_2ms,
            gaps_gt_5ms,
            gaps_gt_8ms,
            gaps_gt_10ms,
            gaps_gt_16ms,
            foreground_ratio: foreground_ratio.clamp(0.0, 1.0),
            rim_input_reports: self.rim_input_reports,
            rim_inputsink_reports: self.rim_inputsink_reports,
            ignored_reports: self.ignored_reports,
            histogram,
            device_name: self.device_name,
            warning,
            log_path: None,
            detail_path: None,
        };
        (timing, intervals)
    }
}

fn count_above(intervals: &[f64], threshold_us: f64) -> u64 {
    intervals.iter().filter(|&&v| v > threshold_us).count() as u64
}

fn histogram_bucket(interval_us: f64) -> usize {
    if !interval_us.is_finite() || interval_us < 0.0 {
        return 0;
    }
    let max_in_range = HISTOGRAM_BUCKETS - 1;
    let idx = (interval_us / HISTOGRAM_BUCKET_US as f64).floor() as usize;
    idx.min(max_in_range)
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let pos = (sorted.len() - 1) as f64 * p;
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    if lo == hi {
        sorted[lo]
    } else {
        let frac = pos - lo as f64;
        sorted[lo] + (sorted[hi] - sorted[lo]) * frac
    }
}

fn stats(intervals: &[f64]) -> IntervalStats {
    if intervals.is_empty() {
        return IntervalStats::default();
    }
    let mut sorted = intervals.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let mean = sorted.iter().sum::<f64>() / sorted.len() as f64;
    let variance = sorted.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / sorted.len() as f64;
    IntervalStats {
        min: sorted[0],
        median: percentile(&sorted, 0.5),
        p95: percentile(&sorted, 0.95),
        p99: percentile(&sorted, 0.99),
        p99_9: percentile(&sorted, 0.999),
        max: *sorted.last().unwrap(),
        mean,
        stdev: variance.sqrt(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-6, "{a} != {b}");
    }

    #[test]
    fn empty_capture_reports_no_samples() {
        let result = Accumulator::new().finish(0, 10_000);
        assert_eq!(result.reports, 0);
        assert_eq!(result.average_hz, 0.0);
        assert_eq!(result.interval_us, IntervalStats::default());
        assert_eq!(result.gaps_gt_2ms, 0);
        assert_eq!(result.gaps_gt_5ms, 0);
        assert_eq!(result.histogram.len(), HISTOGRAM_BUCKETS);
        assert!(result.histogram.iter().all(|&v| v == 0));
        assert!(result.warning.is_some());
    }

    #[test]
    fn steady_1000_hz_samples() {
        let mut acc = Accumulator::new();
        for _ in 0..100 {
            acc.push_interval_us(1_000.0);
        }
        let result = acc.finish(101, 100_000);
        close(result.average_hz, 1000.0);
        close(result.interval_us.min, 1000.0);
        close(result.interval_us.median, 1000.0);
        close(result.interval_us.p95, 1000.0);
        close(result.interval_us.p99, 1000.0);
        close(result.interval_us.max, 1000.0);
        close(result.interval_us.mean, 1000.0);
        close(result.interval_us.stdev, 0.0);
        assert_eq!(result.gaps_gt_2ms, 0);
        assert_eq!(result.gaps_gt_5ms, 0);
        assert_eq!(result.histogram[20], 100);
        assert!(result.warning.is_none());
    }

    #[test]
    fn one_gap_is_counted_and_landed_in_overflow_bucket() {
        let mut acc = Accumulator::new();
        for _ in 0..10 {
            acc.push_interval_us(1_000.0);
        }
        acc.push_interval_us(3_500.0);
        let result = acc.finish(12, 13_500);
        assert_eq!(result.gaps_gt_2ms, 1);
        assert_eq!(result.gaps_gt_5ms, 0);
        close(result.interval_us.median, 1_000.0);
        close(result.interval_us.max, 3_500.0);
        close(result.interval_us.p95, 2_250.0);
        close(result.interval_us.p99, 3_250.0);
        assert_eq!(result.histogram[20], 10);
        assert_eq!(result.histogram[60], 1);
    }

    #[test]
    fn multiple_gaps_are_counted_by_threshold() {
        let mut acc = Accumulator::new();
        acc.push_interval_us(1_000.0);
        acc.push_interval_us(2_100.0);
        acc.push_interval_us(6_000.0);
        let result = acc.finish(4, 10_000);
        assert_eq!(result.gaps_gt_2ms, 2);
        assert_eq!(result.gaps_gt_5ms, 1);
        assert_eq!(result.histogram[42], 1);
        assert_eq!(result.histogram[60], 1);
    }

    #[test]
    fn jittered_intervals_use_interpolated_percentiles() {
        let mut acc = Accumulator::new();
        for value in [800.0, 900.0, 1_000.0, 1_100.0, 1_200.0] {
            acc.push_interval_us(value);
        }
        let result = acc.finish(6, 5_000);
        close(result.interval_us.min, 800.0);
        close(result.interval_us.median, 1_000.0);
        close(result.interval_us.p95, 1_180.0);
        close(result.interval_us.p99, 1_196.0);
        close(result.interval_us.max, 1_200.0);
        close(result.interval_us.mean, 1_000.0);
        close(result.interval_us.stdev, 20_000.0_f64.sqrt());
    }

    #[test]
    fn histogram_bucket_boundaries() {
        assert_eq!(histogram_bucket(0.0), 0);
        assert_eq!(histogram_bucket(49.999), 0);
        assert_eq!(histogram_bucket(50.0), 1);
        assert_eq!(histogram_bucket(2_999.999), 59);
        assert_eq!(histogram_bucket(3_000.0), 60);
        assert_eq!(histogram_bucket(50_000.0), 60);
        assert_eq!(histogram_bucket(-1.0), 0);
        assert_eq!(histogram_bucket(f64::NAN), 0);
    }

    #[test]
    fn invalid_intervals_are_ignored() {
        let mut acc = Accumulator::new();
        acc.push_interval_us(f64::NAN);
        acc.push_interval_us(-5.0);
        acc.push_interval_us(f64::INFINITY);
        let result = acc.finish(1, 1_000);
        assert_eq!(result.interval_us, IntervalStats::default());
        assert_eq!(result.histogram.iter().sum::<u32>(), 0);
    }
}
