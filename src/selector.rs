use anyhow::Result;
use std::io::{BufRead, Write};

pub fn select<R: BufRead, W: Write>(
    candidates: &[String],
    defaults: &[String],
    input: &mut R,
    output: &mut W,
) -> Result<Vec<String>> {
    writeln!(output, "请选择要安装的包（可多选）：")?;
    for (i, name) in candidates.iter().enumerate() {
        writeln!(output, "{}) {name}", i + 1)?;
    }
    let mut selected = Vec::new();
    loop {
        write!(
            output,
            "输入编号、包名，或 . 确认安装（clear 重选，quit 取消）: "
        )?;
        output.flush()?;
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            // Closing the input is not confirmation to install packages.
            writeln!(output, "已取消安装。")?;
            return Ok(Vec::new());
        }
        let answer = line.trim();
        let name = match answer {
            "." | "end" | "ok" | "0" => break,
            "quit" | "cancel" | "exit" => {
                writeln!(output, "已取消安装。")?;
                return Ok(Vec::new());
            }
            "clear" | "reset" => {
                selected.clear();
                writeln!(output, "已清空选择。")?;
                continue;
            }
            "" => continue,
            _ => {
                if let Ok(index) = answer.parse::<usize>() {
                    if let Some(name) = index.checked_sub(1).and_then(|i| candidates.get(i)) {
                        name.clone()
                    } else {
                        writeln!(output, "无效编号: {answer}")?;
                        continue;
                    }
                } else if answer.starts_with(|c: char| c.is_ascii_alphabetic() || c == ':') {
                    answer.into()
                } else {
                    writeln!(output, "无效包名: {answer}")?;
                    continue;
                }
            }
        };
        if selected.contains(&name) {
            writeln!(output, "{name} 已选中，无需重复选择。")?;
        } else {
            selected.push(name);
        }
        writeln!(
            output,
            "已选（{}）：{}",
            selected.len(),
            selected.join("、")
        )?;
    }
    if selected.is_empty() {
        write!(
            output,
            "未选择包，安装默认目标 {}？[Y/n] ",
            defaults.join("、")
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
        writeln!(output, "已取消安装。")?;
    } else {
        writeln!(output, "开始安装：{}", selected.join("、"))?;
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
        assert!(output.contains("已选（1）：one"));
        assert!(output.contains("one 已选中，无需重复选择。"));
        assert!(output.contains("已选（2）：one、two"));
        assert!(output.contains("已选（3）：one、two、custom/repo"));
        assert!(output.contains("开始安装：one、two、custom/repo"));
    }

    #[test]
    fn reset_and_invalid_input_keep_selection_consistent() {
        let (selected, output) = select_with("1\nclear\n99\n!\n2\ncustom/repo\n.\n");
        assert_eq!(selected, ["two", "custom/repo"]);
        assert!(output.contains("已清空选择。"));
        assert!(output.contains("无效编号: 99"));
        assert!(output.contains("无效包名: !"));
        assert!(output.contains("已选（1）：two"));
        assert!(output.contains("开始安装：two、custom/repo"));
    }

    #[test]
    fn cancel_and_eof_do_not_install_unconfirmed_selections() {
        for input in ["quit\n", "1\nquit\n", "1\n", "", ".\nn\n", ".\n"] {
            let (selected, output) = select_with(input);
            assert!(selected.is_empty(), "{input:?}");
            assert!(output.contains("已取消安装。"));
            assert!(!output.contains("开始安装："));
        }
    }

    #[test]
    fn default_targets_and_confirmation_aliases_still_work() {
        for input in [".\ny\n", ".\n\n"] {
            let (selected, output) = select_with(input);
            assert_eq!(selected, ["one", "two"]);
            assert!(output.contains("开始安装：one、two"));
        }
        for confirm in [".", "end", "ok", "0"] {
            let (selected, _) = select_with(&format!("2\n{confirm}\n"));
            assert_eq!(selected, ["two"]);
        }
    }
}
