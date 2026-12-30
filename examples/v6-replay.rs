//! Offline replay: read a SpeedQX report or native JSON from stdin. No discovery or transfers.
use nd_300::speedtest::{
    latency_v6::{score_probes, ProbeSet},
    measurement_v6::{score, Trace},
    plan_v6::{base, confirmations},
};
use serde_json::{json, Value};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let input: Value = serde_json::from_reader(std::io::stdin().lock())?;
    let record = input
        .get("record")
        .or_else(|| input.get("measurement"))
        .unwrap_or(&input);
    let traces: Vec<Trace> = serde_json::from_value(record["traces"].clone())?;
    let probes: Vec<ProbeSet> =
        serde_json::from_value(record.get("probes").cloned().unwrap_or(json!([])))?;
    let deep = input
        .get("profile")
        .or_else(|| input.get("provider_set"))
        .is_some_and(|p| p == "full");
    let sources = input["sources"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let reverse = input["reverse"].as_bool().unwrap_or(false);
    println!(
        "{}",
        json!({
            "base": base(sources, deep, reverse),
            "download": score(&traces, "download", deep),
            "upload": score(&traces, "upload", deep),
            "latency": score_probes(&probes),
            "confirmations": confirmations(&traces, deep, &[])
        })
    );
    Ok(())
}
