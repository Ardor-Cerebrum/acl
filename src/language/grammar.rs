//! Exercise the published token grammar on the same files as the compiler.
//! Only the default-feature test binary includes this recognizer.
use crate::{
    Overrides, compile_design, compile_design_file,
    lexer::{Token, lex},
};
use std::{collections::BTreeMap, fs, path::Path};

struct Grammar(BTreeMap<&'static str, &'static str>);

impl Grammar {
    fn read() -> Self {
        let mut rules = BTreeMap::new();
        for line in include_str!("../../docs/acl.ebnf")
            .lines()
            .filter(|l| !l.is_empty())
        {
            let (name, body) = line.split_once(" ::= ").unwrap();
            assert!(rules.insert(name, body).is_none(), "duplicate rule {name}");
        }
        for body in rules.values() {
            for word in body.split_whitespace() {
                let name = word.trim_end_matches(['?', '*']);
                assert!(
                    name.starts_with('"')
                        || matches!(name, "|" | "id" | "number" | "integer" | "string")
                        || rules.contains_key(name),
                    "undefined rule {name}"
                );
            }
        }
        Self(rules)
    }

    fn accepts(&self, source: &str) -> bool {
        lex(source).is_ok_and(|tokens| self.consume("document", &tokens) == Some(tokens.len() - 1))
    }

    // Alternatives are ordered. A failed sequence consumes no tokens.
    fn consume(&self, name: &str, input: &[Token<'_>]) -> Option<usize> {
        let token = input.first()?.text;
        let matches = match name {
            "id" => token.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_'),
            "number" => token.starts_with(|c: char| c.is_ascii_digit()),
            "integer" => token.parse::<usize>().is_ok(),
            "string" => serde_json::from_str::<String>(token).is_ok(),
            literal if literal.starts_with('"') => token == literal.trim_matches('"'),
            _ => {
                return self.0[name].split(" | ").find_map(|sequence| {
                    let mut used = 0;
                    for word in sequence.split_whitespace() {
                        let symbol = word.trim_end_matches(['?', '*']);
                        if word.ends_with('*') {
                            while let Some(n) = self.consume(symbol, &input[used..]) {
                                assert_ne!(n, 0, "empty repetition of {symbol}");
                                used += n;
                            }
                        } else if word.ends_with('?') {
                            used += self.consume(symbol, &input[used..]).unwrap_or(0);
                        } else {
                            used += self.consume(symbol, &input[used..])?;
                        }
                    }
                    Some(used)
                });
            }
        };
        matches.then_some(1)
    }
}

#[test]
fn acl_grammar_agrees_with_the_compiler() {
    let grammar = Grammar::read();
    let mut dirs = vec![Path::new("examples").to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                dirs.push(path);
            } else if matches!(
                path.extension().and_then(|s| s.to_str()),
                Some("acl" | "asm" | "part")
            ) {
                let source = fs::read_to_string(&path).unwrap();
                if crate::SourceHeader::parse(&source).unwrap().dialect != "acl 1" {
                    continue;
                }
                assert!(
                    grammar.accepts(&source),
                    "grammar rejected {}",
                    path.display()
                );
                compile_design_file(&path, &Overrides::new(), None)
                    .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            }
        }
    }
    let pad = include_str!("../../examples/pad.acl");
    let typed = pad
        .replace("width =", "width: length =")
        .replace("rect(width,", "rect(width + 2,");
    assert!(grammar.accepts(&typed));
    compile_design(&typed, &Overrides::new()).unwrap();

    let board = include_str!("../../examples/xiao/carrier.acl");
    for source in [
        typed.replace("width + 2", "width +"),
        pad.replace("12..50 mm", "12.."),
        pad.replace("on xy", "xy"),
        pad.replace("plan, 4 mm", "both: true, plan, 4 mm"),
        format!("{pad} trailing"),
        board.replace("module electronics ", ""),
        board.replace("port usb =", "port usb"),
    ] {
        assert!(!grammar.accepts(&source), "grammar accepted {source}");
        assert!(
            compile_design(&source, &Overrides::new()).is_err(),
            "compiler accepted {source}"
        );
    }
}
