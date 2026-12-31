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

const LOAD_AND_RUN: &str = "Load and run first program";
const DIRECTORY: &str = "Display disk directory";
const LOAD_SCRIPT: &str = "LOAD\"*\",8,1\n{WAIT READY}\nRUN";
const DIRECTORY_SCRIPT: &str = "LOAD\"$\",8\n{WAIT READY}\nLIST";

pub(super) fn upgrade_waits(commands: &mut [QuickCommand]) {
    for c in commands {
        if c.literal || !c.enter || c.delay_ms != 250 {
            continue;
        }
        match (c.name.as_str(), c.text.as_str()) {
            (LOAD_AND_RUN, "LOAD\"*\",8,1\n{WAIT 8000}\nRUN") => c.text = LOAD_SCRIPT.into(),
            (DIRECTORY, "LOAD\"$\",8\n{WAIT 3000}\nLIST") => c.text = DIRECTORY_SCRIPT.into(),
            _ => {}
        }
    }
}

pub(super) fn presets() -> Vec<QuickCommand> {
    [
        (LOAD_AND_RUN, LOAD_SCRIPT),
        ("Load first program", "LOAD\"*\",8,1"),
        (DIRECTORY, DIRECTORY_SCRIPT),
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
fn only_upgrade_old_stock_waits_once_and_keep_user_shortcuts() {
    let mut old = presets();
    old[0].text = "LOAD\"*\",8,1\n{WAIT 8000}\nRUN".into();
    old[0].favorite = true;
    old[0].shortcut = 2;
    old[2].text = "LOAD\"$\",8\n{WAIT 3000}\nLIST".into();
    let mut custom = old[0].clone();
    custom.text = custom.text.replace("8000", "12000");
    old.push(custom);
    old.push(QuickCommand {
        name: "My load".into(),
        ..old[0].clone()
    });
    let text = format!("quick_commands\t{}\n", serde_json::to_string(&old).unwrap());
    let mut migrated = super::Settings::from_text(&text);
    assert_eq!(migrated.quick_commands[0].text, LOAD_SCRIPT);
    assert!(migrated.quick_commands[0].favorite);
    assert_eq!(migrated.quick_commands[0].shortcut, 2);
    assert_eq!(migrated.quick_commands[2].text, DIRECTORY_SCRIPT);
    assert_eq!(migrated.quick_commands[3..], old[3..]);
    // Reverting the wait explicitly in the editor must survive a restart.
    migrated.quick_commands = old.clone();
    assert_eq!(
        super::Settings::from_text(&migrated.to_text()).quick_commands,
        old
    );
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
