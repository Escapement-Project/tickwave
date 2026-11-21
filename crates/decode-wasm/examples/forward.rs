//! The forward pass the browser runs, natively, timed: the reference for the module's speed.
//!
//! `cargo run --release -p escapement-tickwave-decode-wasm --example forward -- REC RECIPE [KEEP]`
//!
//! KEEP 1 keeps every whole item; 0, the default, keeps none.
use std::time::Instant;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let [_, rec, recipe, rest @ ..] = &args[..] else {
        return Err("give a recording and a recipe".into());
    };
    let keep = rest.first().is_some_and(|k| k == "1");
    let bytes = std::fs::read(rec).map_err(|e| e.to_string())?;
    let recipe = std::fs::read_to_string(recipe).map_err(|e| e.to_string())?;
    let t = Instant::now();
    let pass = escapement_tickwave_decode_wasm::run(bytes, &recipe, keep)?;
    println!("{rec}: {:.3} s, {pass:?}", t.elapsed().as_secs_f64());
    Ok(())
}
