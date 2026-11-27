#[path = "../src/model.rs"]
mod model;

#[test]
fn parses_a_real_engine_state() {
    let Ok(path) = std::env::var("DBDECK_SAMPLE") else { return };
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let r: Result<model::EngineState, _> = serde_json::from_value(v["state"].clone());
    if let Err(e) = &r {
        panic!("{e}");
    }
}
