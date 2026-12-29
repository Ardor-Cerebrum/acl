use crate::Diagnostic;

#[derive(Clone, Copy)]
pub(crate) struct Token<'a> {
    pub text: &'a str,
    pub line: usize,
    pub start: usize,
    pub column: usize,
}

impl Token<'_> {
    pub fn error(self, message: impl Into<String>) -> Diagnostic {
        Diagnostic {
            line: self.line,
            column: self.column,
            message: message.into(),
        }
    }
}

pub(crate) fn lex(source: &str) -> Result<Vec<Token<'_>>, Diagnostic> {
    let mut result = Vec::new();
    let mut rest = source;
    let mut closing = Vec::new();
    let (mut line, mut column) = (1, 1);
    if source.len() > 1024 * 1024 {
        return Err(Token {
            text: "",
            start: source.len() - rest.len(),
            line,
            column,
        }
        .error("source exceeds 1 MiB"));
    }
    while let Some(first) = rest.chars().next() {
        if first.is_whitespace() {
            if first == '\n' {
                line += 1;
                column = 1;
            } else {
                column += 1;
            }
            rest = &rest[first.len_utf8()..];
            continue;
        }
        if rest.starts_with("//") {
            let n = rest.find('\n').unwrap_or(rest.len());
            column += rest[..n].chars().count();
            rest = &rest[n..];
            continue;
        }
        let mut token = Token {
            text: "",
            start: source.len() - rest.len(),
            line,
            column,
        };
        let n = if first == '"' {
            let mut escaped = false;
            let mut end = None;
            for (i, ch) in rest.char_indices().skip(1) {
                if ch == '\n' {
                    break;
                }
                if ch == '"' && !escaped {
                    end = Some(i + 1);
                    break;
                }
                escaped = !escaped && ch == '\\';
            }
            end.ok_or_else(|| token.error("unterminated string"))?
        } else if first.is_ascii_alphabetic() || first == '_' {
            rest.bytes()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
                .count()
        } else if first.is_ascii_digit() {
            let n = rest.bytes().take_while(u8::is_ascii_digit).count();
            if rest[n..].starts_with('.') && !rest[n..].starts_with("..") {
                n + 1 + rest[n + 1..].bytes().take_while(u8::is_ascii_digit).count()
            } else {
                n
            }
        } else if rest.starts_with("..") {
            2
        } else if "()[]{}+-*/,.:=&<>!^%".contains(first) {
            1
        } else {
            return Err(token.error(format!("unexpected character {first:?}")));
        };
        token.text = &rest[..n];
        if result.len() == 100_000 {
            return Err(token.error("too many tokens"));
        }
        match token.text {
            "(" => closing.push(")"),
            "[" => closing.push("]"),
            "{" => closing.push("}"),
            ")" | "]" | "}" if closing.pop() != Some(token.text) => {
                return Err(token.error("unmatched closing delimiter"));
            }
            _ => {}
        }
        if closing.len() > 96 {
            return Err(token.error("delimiter nesting exceeds 96"));
        }
        result.push(token);
        column += token.text.chars().count();
        rest = &rest[n..];
    }
    result.push(Token {
        text: "",
        start: source.len() - rest.len(),
        line,
        column,
    });
    Ok(result)
}
