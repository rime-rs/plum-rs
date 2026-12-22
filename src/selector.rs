use anyhow::Result;
use std::io::{BufRead, Write};

pub fn select<R: BufRead, W: Write>(
    candidates: &[String],
    defaults: &[String],
    input: &mut R,
    output: &mut W,
) -> Result<Vec<String>> {
    writeln!(output, "{}", tr!("selector-title"))?;
    for (i, name) in candidates.iter().enumerate() {
        writeln!(output, "{}) {name}", i + 1)?;
    }
    let mut selected = Vec::new();
    loop {
        write!(output, "{} ", tr!("selector-prompt"))?;
        output.flush()?;
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            // Closing the input is not confirmation to install packages.
            writeln!(output, "{}", tr!("selector-cancelled"))?;
            return Ok(Vec::new());
        }
        let answer = line.trim();
        let name = match answer {
            "." | "end" | "ok" | "0" => break,
            "quit" | "cancel" | "exit" => {
                writeln!(output, "{}", tr!("selector-cancelled"))?;
                return Ok(Vec::new());
            }
            "clear" | "reset" => {
                selected.clear();
                writeln!(output, "{}", tr!("selector-cleared"))?;
                continue;
            }
            "" => continue,
            _ => {
                if let Ok(index) = answer.parse::<usize>() {
                    if let Some(name) = index.checked_sub(1).and_then(|i| candidates.get(i)) {
                        name.clone()
                    } else {
                        writeln!(
                            output,
                            "{}",
                            tr!("selector-invalid-number", "answer" => answer)
                        )?;
                        continue;
                    }
                } else if answer.starts_with(|c: char| c.is_ascii_alphabetic() || c == ':') {
                    answer.into()
                } else {
                    writeln!(
                        output,
                        "{}",
                        tr!("selector-invalid-name", "answer" => answer)
                    )?;
                    continue;
                }
            }
        };
        if selected.contains(&name) {
            writeln!(output, "{}", tr!("selector-duplicate", "name" => name))?;
        } else {
            selected.push(name);
        }
        writeln!(
            output,
            "{}",
            tr!("selector-selected", "count" => selected.len(), "names" => crate::localization::list(&selected))
        )?;
    }
    if selected.is_empty() {
        write!(
            output,
            "{} ",
            tr!("selector-default", "names" => crate::localization::list(defaults))
        )?;
        output.flush()?;
        let mut line = String::new();
        if input.read_line(&mut line)? > 0
            && (line.trim().is_empty() || line.trim().starts_with(['y', 'Y']))
        {
            selected.extend_from_slice(defaults);
        }
    }
    if selected.is_empty() {
        writeln!(output, "{}", tr!("selector-cancelled"))?;
    } else {
        writeln!(
            output,
            "{}",
            tr!("selector-install", "names" => crate::localization::list(&selected))
        )?;
    }
    output.flush()?;
    Ok(selected)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn select_with(input: &str) -> (Vec<String>, String) {
        let names = vec!["one".into(), "two".into()];
        let mut output = Vec::new();
        let selected = select(&names, &names, &mut input.as_bytes(), &mut output).unwrap();
        (selected, String::from_utf8(output).unwrap())
    }

    #[test]
    fn menu_reports_selections_and_ignores_duplicates() {
        let (selected, output) = select_with("1\none\n2\ncustom/repo\n.\n");
        assert_eq!(selected, ["one", "two", "custom/repo"]);
        assert!(output.contains(&tr!("selector-selected", "count" => 1, "names" => "one")));
        assert!(output.contains(&tr!("selector-duplicate", "name" => "one")));
        assert!(output.contains(&tr!("selector-selected", "count" => 2, "names" => crate::localization::list(&["one".into(), "two".into()]))));
        assert!(output.contains(&tr!("selector-selected", "count" => 3, "names" => crate::localization::list(&["one".into(), "two".into(), "custom/repo".into()]))));
        assert!(output.contains(&tr!("selector-install", "names" => crate::localization::list(&["one".into(), "two".into(), "custom/repo".into()]))));
    }

    #[test]
    fn reset_and_invalid_input_keep_selection_consistent() {
        let (selected, output) = select_with("1\nclear\n99\n!\n2\ncustom/repo\n.\n");
        assert_eq!(selected, ["two", "custom/repo"]);
        assert!(output.contains(&tr!("selector-cleared")));
        assert!(output.contains(&tr!("selector-invalid-number", "answer" => 99)));
        assert!(output.contains(&tr!("selector-invalid-name", "answer" => "!")));
        assert!(output.contains(&tr!("selector-selected", "count" => 1, "names" => "two")));
        assert!(output.contains(&tr!("selector-install", "names" => crate::localization::list(&["two".into(), "custom/repo".into()]))));
    }

    #[test]
    fn cancel_and_eof_do_not_install_unconfirmed_selections() {
        for input in ["quit\n", "1\nquit\n", "1\n", "", ".\nn\n", ".\n"] {
            let (selected, output) = select_with(input);
            assert!(selected.is_empty(), "{input:?}");
            assert!(output.contains(&tr!("selector-cancelled")));
            assert!(!output.contains(&tr!("selector-install", "names" => "one")));
        }
    }

    #[test]
    fn default_targets_and_confirmation_aliases_still_work() {
        for input in [".\ny\n", ".\n\n"] {
            let (selected, output) = select_with(input);
            assert_eq!(selected, ["one", "two"]);
            assert!(output.contains(&tr!("selector-install", "names" => crate::localization::list(&["one".into(), "two".into()]))));
        }
        for confirm in [".", "end", "ok", "0"] {
            let (selected, _) = select_with(&format!("2\n{confirm}\n"));
            assert_eq!(selected, ["two"]);
        }
    }
}
