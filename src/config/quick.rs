#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct QuickCommand {
    pub name: String,
    pub text: String,
    pub delay_ms: u32,
    pub enter: bool,
    pub favorite: bool,
    pub shortcut: u8,
    pub literal: bool,
}

impl Default for QuickCommand {
    fn default() -> Self {
        Self {
            name: String::new(),
            text: String::new(),
            delay_ms: 250,
            enter: true,
            favorite: false,
            shortcut: 0,
            literal: false,
        }
    }
}

pub(super) fn presets() -> Vec<QuickCommand> {
    [
        (
            "Load and run first program",
            "LOAD\"*\",8,1\n{WAIT 8000}\nRUN",
        ),
        ("Load first program", "LOAD\"*\",8,1"),
        ("Display disk directory", "LOAD\"$\",8\n{WAIT 3000}\nLIST"),
        ("Run program", "RUN"),
        ("List program", "LIST"),
        ("Clear screen", "{CLEAR}"),
        ("New BASIC program", "NEW"),
        ("Check free memory", "PRINT FRE(0)"),
        ("Black border", "POKE 53280,0"),
        ("Black background", "POKE 53281,0"),
    ]
    .into_iter()
    .map(|(name, text)| QuickCommand {
        name: name.into(),
        text: text.into(),
        ..Default::default()
    })
    .collect()
}

#[test]
fn macros_round_trip_in_settings() {
    let mut s = super::Settings::default();
    s.quick_commands.push(QuickCommand {
        name: "Test".into(),
        text: "10 PRINT \"HI\"\n{WAIT 500}\nRUN".into(),
        delay_ms: 750,
        shortcut: 4,
        favorite: true,
        ..Default::default()
    });
    assert_eq!(
        super::Settings::from_text(&s.to_text()).quick_commands,
        s.quick_commands
    );
}
