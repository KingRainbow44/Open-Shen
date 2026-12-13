//! Reads a server's `/metrics` page into one number per metric.

use std::collections::BTreeMap;

/// Every sample of the page, summed over its labels by name.
///
/// Quantiles keep their label (`name{quantile="0.99"}`) and, like ratios, take the highest value.
/// A `state` label also keeps its own total, as `name{state="online"}`.
/// A `router` label also keeps the deepest one, as `name{max}`.
/// Buckets are skipped.
pub(crate) fn totals(page: &str) -> BTreeMap<String, f64> {
    let mut totals = BTreeMap::new();

    for (name, labels, value) in page.lines().filter_map(sample) {
        if name.ends_with("_bucket") {
            continue;
        }

        match label(labels, "quantile") {
            Some(quantile) => {
                let key = format!("{name}{{quantile=\"{quantile}\"}}");
                keep_highest(&mut totals, key, value);
            }
            None if name.ends_with("_ratio") => keep_highest(&mut totals, name.to_owned(), value),
            None => {
                *totals.entry(name.to_owned()).or_insert(0.0) += value;
                if label(labels, "router").is_some() {
                    keep_highest(&mut totals, format!("{name}{{max}}"), value);
                }
                if let Some(state) = label(labels, "state") {
                    *totals
                        .entry(format!("{name}{{state=\"{state}\"}}"))
                        .or_insert(0.0) += value;
                }
            }
        }
    }

    totals
}

fn keep_highest(totals: &mut BTreeMap<String, f64>, key: String, value: f64) {
    let seen = totals.entry(key).or_insert(f64::NEG_INFINITY);
    *seen = value.max(*seen);
}

/// The `process` label the bootstrap puts on every metric: a server kind or `all-in-one`.
pub(crate) fn process_label(page: &str) -> Option<String> {
    page.lines()
        .filter_map(sample)
        .find_map(|(_, labels, _)| label(labels, "process"))
        .map(str::to_owned)
}

/// `name{labels} value [timestamp]` as name, the text between the braces and the value.
fn sample(line: &str) -> Option<(&str, &str, f64)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }

    let (name, labels, rest) = match line.find('{') {
        Some(open) => {
            let close = line.rfind('}')?;
            (&line[..open], &line[open + 1..close], &line[close + 1..])
        }
        None => {
            let (name, rest) = line.split_once(' ')?;
            (name, "", rest)
        }
    };
    let value = rest.split_whitespace().next()?.parse().ok()?;

    Some((name, labels, value))
}

/// The value of `key` in `a="1",b="2"`.
///
/// Open Shen's label values never hold a quote, so none is unescaped.
fn label<'a>(labels: &'a str, key: &str) -> Option<&'a str> {
    let start = labels.find(&format!("{key}=\""))? + key.len() + 2;
    let len = labels[start..].find('"')?;
    Some(&labels[start..start + len])
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"# HELP open_shen_gate_sessions Sessions.
# TYPE open_shen_gate_sessions gauge
open_shen_gate_sessions{process="all-in-one",region="dev",server_id="1",version="v72"} 12
open_shen_gate_sessions{process="all-in-one",region="dev",server_id="1",version="none"} 3
open_shen_game_ticks_total{process="all-in-one"} 4.5e3
open_shen_game_tick_seconds{process="all-in-one",quantile="0.99"} 0.012
open_shen_game_tick_seconds{process="all-in-one",quantile="0.99",kind="home"} 0.031
open_shen_game_tick_seconds_sum{process="all-in-one"} 2.5
open_shen_x_bucket{le="+Inf"} 7
open_shen_bare 1 1700000000000
open_shen_quoted{note="a } b"} 2
open_shen_game_players{process="all-in-one",state="online"} 7
open_shen_game_players{process="all-in-one",state="held"} 2
open_shen_gate_udp_busy_ratio{process="all-in-one",shard="0"} 0.2
open_shen_gate_udp_busy_ratio{process="all-in-one",shard="1"} 0.7
open_shen_gate_router_queue_depth{process="all-in-one",router="0"} 3
open_shen_gate_router_queue_depth{process="all-in-one",router="1"} 8
"#;

    #[test]
    fn samples_sum_over_labels_and_quantiles_keep_their_highest() {
        let totals = totals(PAGE);
        assert_eq!(totals["open_shen_gate_sessions"], 15.0);
        assert_eq!(totals["open_shen_game_ticks_total"], 4500.0);
        assert_eq!(
            totals["open_shen_game_tick_seconds{quantile=\"0.99\"}"],
            0.031
        );
        assert_eq!(totals["open_shen_game_tick_seconds_sum"], 2.5);
        assert_eq!(totals["open_shen_bare"], 1.0);
        assert_eq!(totals["open_shen_quoted"], 2.0);
        assert!(!totals.contains_key("open_shen_x_bucket"));
    }

    #[test]
    fn router_queues_sum_and_keep_the_deepest_one() {
        let totals = totals(PAGE);
        assert_eq!(totals["open_shen_gate_router_queue_depth"], 11.0);
        assert_eq!(totals["open_shen_gate_router_queue_depth{max}"], 8.0);
    }

    #[test]
    fn a_state_label_keeps_its_own_total_and_ratios_take_their_peak() {
        let totals = totals(PAGE);
        assert_eq!(totals["open_shen_game_players"], 9.0);
        assert_eq!(totals["open_shen_game_players{state=\"online\"}"], 7.0);
        assert_eq!(totals["open_shen_gate_udp_busy_ratio"], 0.7);
    }

    #[test]
    fn the_process_label_comes_from_the_first_sample_carrying_it() {
        assert_eq!(process_label(PAGE).as_deref(), Some("all-in-one"));
        assert_eq!(process_label("up 1\n"), None);
    }
}
