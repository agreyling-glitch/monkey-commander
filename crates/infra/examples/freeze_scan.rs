//! JSON lines bridge for scripts/freeze_scan.py. No device connections.
use monkey_commander_infra::ultimate::monkey::{
    game::Program, transparent::snapshot::capture::SavedGame,
};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead},
    path::Path,
};

fn inspect(path: &Path) -> Result<Value, String> {
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mfreeze"))
    {
        let (s, _) = SavedGame::inspect(path)?;
        return Ok(
            json!({"hash":s.game.id,"name":s.game.name,"profile":s.profile,"eligible":s.eligible.is_ok(),"slot":s.slot}),
        );
    }
    let b = std::fs::read(path).map_err(|e| e.to_string())?;
    Ok(match Program::parse(&b) {
        Ok(p) => json!({"accepted":true,"detail":p.description(),"hash":p.fingerprint()}),
        Err(e) => json!({"accepted":false,"detail":e}),
    })
}
fn main() -> io::Result<()> {
    for line in io::stdin().lock().lines() {
        let result = inspect(Path::new(&line?)).unwrap_or_else(|error| json!({"error":error}));
        println!("{result}");
    }
    Ok(())
}
