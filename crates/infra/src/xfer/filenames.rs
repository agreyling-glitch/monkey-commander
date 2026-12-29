//! A conservative destination alphabet for Ultimate FTP transfers. A name
//! accepted on upload may be unreadable in a subsequent directory listing.
//! Suggestions are for review only. Never apply them to the original path.

use monkey_commander_domain::{rename, tr};

pub fn validate(name: &str) -> Result<(), String> {
    if !name.is_ascii() || name.contains('\x7f') {
        return Err(tr!(
            "Используйте печатные символы ASCII, чтобы Ultimate мог передать имя обратно.",
            "Use printable ASCII so the Ultimate can report the name back."
        )
        .into());
    }
    if let Some(problem) = rename::validate_name(name) {
        return Err(problem.to_string());
    }
    Ok(())
}

/// Keep valid names exactly as supplied, including case and internal spaces.
pub fn suggestion(name: &str) -> Option<String> {
    if validate(name).is_ok() {
        return None;
    }
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => out.push('_'),
            c if c.is_control() => out.push('_'),
            c if c.is_ascii() => out.push(c),
            c if c.is_whitespace() => out.push(' '),
            '\u{0300}'..='\u{036f}' | '\u{fe00}'..='\u{fe0f}' => (),
            '‐'..='―' | '−' => out.push('-'),
            '‘'..='‟' | '«' | '»' => out.push('\''),
            '…' => out.push_str("..."),
            _ => latin_or_fallback(c, &mut out),
        }
    }
    out.truncate(out.trim_end_matches([' ', '.']).len());
    // Shorten only the stem when the final extension can still fit.
    if out.len() > 255 {
        let (stem, ext) = rename::split_name(&out, false);
        if (1..=253).contains(&ext.len()) {
            out.replace_range(254 - ext.len()..stem.len(), "");
        } else {
            out.truncate(255);
            out.truncate(out.trim_end_matches([' ', '.']).len());
        }
    }
    if rename::validate_name(&out) == Some(rename::Problem::Reserved) {
        if out.len() == 255 {
            out.replace_range(..1, "_");
        } else {
            out.insert(0, '_');
        }
    }
    if out.is_empty() {
        out.push_str("Item");
    }
    debug_assert!(validate(&out).is_ok());
    Some(out)
}

fn latin_or_fallback(c: char, out: &mut String) {
    let text = match c.to_lowercase().next().unwrap() {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'æ' => "ae",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'ð' | 'ď' | 'đ' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'ĥ' | 'ħ' => "h",
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' | 'i' => "i",
        'ĳ' => "ij",
        'ĵ' => "j",
        'ķ' => "k",
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
        'ñ' | 'ń' | 'ņ' | 'ň' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
        'œ' => "oe",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
        'ß' => "ss",
        'ţ' | 'ť' | 'ŧ' | 'ț' => "t",
        'þ' => "th",
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
        'ŵ' => "w",
        'ý' | 'ÿ' | 'ŷ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        _ => "_",
    };
    let start = out.len();
    out.push_str(text);
    if c.is_uppercase() {
        out[start..].make_ascii_uppercase();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_portable_names_and_extensions() {
        for name in [
            "Side #2 [EasyFlash] (v1.0).CRT",
            ".config",
            "a+b = 42!",
            &"x".repeat(255),
        ] {
            assert!(validate(name).is_ok());
            assert_eq!(suggestion(name), None);
        }
        for (name, expected) in [
            (
                "Icicle Race (Lønningdal).crt",
                "Icicle Race (Lonningdal).crt",
            ),
            ("Øresund – Århus Æble", "Oresund - Arhus AEble"),
            ("Straße ‘für’ cafe\u{301}.D64", "Strasse 'fur' cafe.D64"),
            ("München…\u{a0}disk 🐵.prg", "Munchen... disk _.prg"),
            ("CØN.sid", "_CON.sid"),
            ("file?.. ", "file_"),
        ] {
            assert_eq!(suggestion(name).as_deref(), Some(expected));
        }
    }

    #[test]
    fn suggestions_are_valid_single_components_even_after_expansion() {
        let long = format!("{}.d81", "Æ".repeat(160));
        assert_eq!(
            suggestion(&long),
            Some(format!("{}A.d81", "AE".repeat(125)))
        );
        for name in [
            "",
            ".",
            "..",
            "  ",
            "NUL",
            "lpt2.jpg",
            "x\x7f",
            "a\nb",
            "../path",
            "a\\b",
            "x*y",
            "a:|<>b",
            "?.crt",
            &long,
            &format!("{}X", " ".repeat(260)),
            &format!("CON.{}", "a".repeat(251)),
            &format!("a.{}", "b".repeat(256)),
        ] {
            assert!(validate(name).is_err());
            let safe = suggestion(name).unwrap();
            assert!(validate(&safe).is_ok(), "{safe}");
            assert!(suggestion(&safe).is_none());
        }
    }
}
