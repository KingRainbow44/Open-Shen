use open_shen_protobuf::MaskStep;

/// `(value - 7) ^ 555` to `[Sub(7), Xor(555)]`; left-deep chains of `+`, `-`, `^` only.
pub(crate) fn parse_mask(text: &str) -> Result<Vec<MaskStep>, String> {
    let tokens = tokenize(text)?;
    let mut parser = Parser {
        tokens: &tokens,
        position: 0,
        steps: Vec::new(),
    };
    parser.expression()?;
    if let Some(token) = parser.peek() {
        return Err(format!("unexpected {token:?} after the expression"));
    }
    Ok(parser.steps)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token {
    Value,
    Open,
    Close,
    Plus,
    Minus,
    Caret,
    Integer(u64),
}

fn tokenize(text: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let mut rest = text.trim_start();
    while let Some(first) = rest.chars().next() {
        let (token, len) = match first {
            '(' => (Token::Open, 1),
            ')' => (Token::Close, 1),
            '+' => (Token::Plus, 1),
            '-' => (Token::Minus, 1),
            '^' => (Token::Caret, 1),
            '0'..='9' => {
                let len = rest
                    .find(|c: char| !c.is_ascii_alphanumeric())
                    .unwrap_or(rest.len());
                let digits = &rest[..len];
                let value = digits
                    .parse()
                    .map_err(|_| format!("`{digits}` is not a decimal 64-bit integer"))?;
                (Token::Integer(value), len)
            }
            _ if rest.starts_with("value") => (Token::Value, "value".len()),
            _ => return Err(format!("unexpected `{first}`")),
        };
        tokens.push(token);
        rest = rest[len..].trim_start();
    }
    Ok(tokens)
}

struct Parser<'t> {
    tokens: &'t [Token],
    position: usize,
    steps: Vec<MaskStep>,
}

impl Parser<'_> {
    fn peek(&self) -> Option<Token> {
        self.tokens.get(self.position).copied()
    }

    fn next(&mut self) -> Option<Token> {
        let token = self.peek();
        self.position += 1;
        token
    }

    fn expression(&mut self) -> Result<(), String> {
        match self.next() {
            Some(Token::Value) => {}
            Some(Token::Open) => {
                self.expression()?;
                if self.next() != Some(Token::Close) {
                    return Err("missing `)`".to_owned());
                }
            }
            other => return Err(format!("expected `value` or `(`, found {other:?}")),
        }
        while let Some(token @ (Token::Plus | Token::Minus | Token::Caret)) = self.peek() {
            self.position += 1;
            let operand = self.operand()?;
            self.steps.push(match token {
                Token::Plus => MaskStep::Add(operand),
                Token::Minus => MaskStep::Sub(operand),
                _ => MaskStep::Xor(operand),
            });
        }
        Ok(())
    }

    /// Two's complement for a leading `-`, as the wrapping steps expect.
    fn operand(&mut self) -> Result<u64, String> {
        let negative = self.peek() == Some(Token::Minus);
        if negative {
            self.position += 1;
        }
        match self.next() {
            Some(Token::Integer(value)) if negative => Ok(value.wrapping_neg()),
            Some(Token::Integer(value)) => Ok(value),
            other => Err(format!("expected an integer operand, found {other:?}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_expression_parses_into_left_to_right_steps() {
        assert_eq!(
            parse_mask("(value - 7) ^ 555"),
            Ok(vec![MaskStep::Sub(7), MaskStep::Xor(555)])
        );
        assert_eq!(
            parse_mask("((value + 1) - 2) ^ 3"),
            Ok(vec![MaskStep::Add(1), MaskStep::Sub(2), MaskStep::Xor(3)])
        );
        assert_eq!(parse_mask("value"), Ok(vec![]));
        assert_eq!(parse_mask("value^9"), Ok(vec![MaskStep::Xor(9)]));
    }

    #[test]
    fn mask_with_a_negative_operand_parses() {
        assert_eq!(
            parse_mask("value + -123"),
            Ok(vec![MaskStep::Add(-123i64 as u64)])
        );
        assert_eq!(
            parse_mask("(value ^ -1)"),
            Ok(vec![MaskStep::Xor(u64::MAX)])
        );
    }

    #[test]
    fn right_nested_mask_expression_is_rejected() {
        assert!(parse_mask("value - (value ^ 3)").is_err());
        assert!(parse_mask("value - (3)").is_err());
        assert!(parse_mask("value + value").is_err());
        assert!(parse_mask("(value - 7").is_err());
    }

    #[test]
    fn mask_with_a_foreign_token_is_rejected() {
        assert!(parse_mask("value * 3").is_err());
        assert!(parse_mask("val - 3").is_err());
        assert!(parse_mask("value - 0x10").is_err());
        assert!(parse_mask("value - 99999999999999999999999").is_err());
        assert!(parse_mask("").is_err());
        assert!(parse_mask("value 3").is_err());
    }
}
