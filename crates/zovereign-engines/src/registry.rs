//! Pluggable `SwapEngine` registry for the five prototype pairs.

use zovereign_core::{PairInfo, Result, SwapError, SwapPair};

use crate::demo::{run_pair_demo, PairDemoKind, PairDemoReport};

/// Registry of local/simnet swap adapters.
#[derive(Clone, Copy, Debug, Default)]
pub struct EngineRegistry;

impl EngineRegistry {
    pub fn new() -> Self {
        Self
    }

    pub fn pairs(&self) -> Vec<PairInfo> {
        SwapPair::ALL.iter().copied().map(SwapPair::info).collect()
    }

    pub fn info(&self, pair: SwapPair) -> PairInfo {
        pair.info()
    }

    pub fn parse_pair(&self, name: &str) -> Result<SwapPair> {
        SwapPair::parse(name)
    }

    pub fn run_demo(
        &self,
        pair: SwapPair,
        kind: PairDemoKind,
        workdir: &std::path::Path,
    ) -> Result<PairDemoReport> {
        if !SwapPair::ALL.contains(&pair) {
            return Err(SwapError::Other(format!("pair {pair} is not registered")));
        }
        run_pair_demo(pair, kind, workdir)
    }
}

/// Format the registry table for CLI output.
pub fn format_pair_table(registry: &EngineRegistry) -> String {
    let mut out = String::from(
        "pair       base  quote  status                                         guardrails\n",
    );
    for info in registry.pairs() {
        out.push_str(&format!(
            "{:<10} {:<5} {:<6} {:<46} {}\n",
            info.id,
            info.base_asset,
            info.quote_asset,
            info.status.as_str(),
            info.network_guardrails
        ));
        out.push_str(&format!("           construction: {}\n", info.construction));
        out.push_str(&format!(
            "           live boundary: {}\n",
            info.live_boundary
        ));
    }
    out
}
