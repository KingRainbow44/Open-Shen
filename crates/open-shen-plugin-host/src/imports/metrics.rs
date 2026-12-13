//! The `metrics` imports: counters, gauges and histograms in the plugin's series.

use crate::instance::state::InstanceState;
use crate::wit::metrics;

impl metrics::Host for InstanceState {
    fn counter_add(&mut self, name: String, value: u64) {
        self.plugin().series.counter_add(&name, value);
    }

    fn gauge_set(&mut self, name: String, value: f64) {
        self.plugin().series.gauge_set(&name, value);
    }

    fn histogram_record(&mut self, name: String, value: f64) {
        self.plugin().series.histogram_record(&name, value);
    }
}
