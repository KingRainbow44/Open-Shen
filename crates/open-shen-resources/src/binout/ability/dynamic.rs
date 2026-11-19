//! Ability config numbers: a constant, an override key, or a postfix expression.

use serde::Deserialize;
use serde::de::{Deserializer, Error as _};
use serde_json::Value;

use crate::binout::ability::{AbilityKey, key_hash};

#[derive(Clone, Debug, PartialEq)]
pub enum DynamicFloat {
    Const(f32),
    Key(AbilityKey),
    /// `[0.2, "HealAmount", "MUL"]`, evaluated in postfix order.
    Expr(Box<[Token]>),
}

impl Default for DynamicFloat {
    fn default() -> Self {
        Self::Const(0.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Token {
    Num(f32),
    Key(AbilityKey),
    Op(Op),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
}

impl DynamicFloat {
    /// `None` for an expression that underflows or leaves more than one value.
    pub fn eval(&self, mut lookup: impl FnMut(AbilityKey) -> f32) -> Option<f32> {
        let tokens = match self {
            Self::Const(value) => return Some(*value),
            Self::Key(key) => return Some(lookup(*key)),
            Self::Expr(tokens) => tokens,
        };

        let mut stack = Vec::with_capacity(tokens.len());
        for token in tokens {
            let value = match *token {
                Token::Num(value) => value,
                Token::Key(key) => lookup(key),
                Token::Op(op) => {
                    let right = stack.pop()?;
                    let left = stack.pop()?;
                    op.apply(left, right)
                }
            };
            stack.push(value);
        }

        match stack.as_slice() {
            [value] => Some(*value),
            _ => None,
        }
    }

    fn from_value(value: &Value) -> Result<Self, String> {
        match value {
            Value::Number(number) => Ok(Self::Const(float(number)?)),
            Value::String(text) => Ok(match string_token(text) {
                Token::Num(value) => Self::Const(value),
                Token::Key(key) => Self::Key(key),
                Token::Op(_) => Self::Key(key_hash(text)),
            }),
            Value::Array(items) => {
                let tokens: Result<Vec<Token>, String> =
                    items.iter().map(Token::from_value).collect();
                Ok(Self::Expr(tokens?.into()))
            }
            other => Err(format!("{other} is not a number, key or expression")),
        }
    }
}

impl Token {
    fn from_value(value: &Value) -> Result<Self, String> {
        match value {
            Value::Number(number) => Ok(Self::Num(float(number)?)),
            Value::String(name) => Ok(Op::from_name(name).map_or(string_token(name), Self::Op)),
            other => Err(format!("{other} is not an expression token")),
        }
    }
}

impl Op {
    fn from_name(name: &str) -> Option<Self> {
        match name {
            "ADD" => Some(Self::Add),
            "SUB" => Some(Self::Sub),
            "MUL" => Some(Self::Mul),
            "DIV" => Some(Self::Div),
            _ => None,
        }
    }

    fn apply(self, left: f32, right: f32) -> f32 {
        match self {
            Self::Add => left + right,
            Self::Sub => left - right,
            Self::Mul => left * right,
            // Official `evaluate` keeps the dividend below this, not infinity.
            Self::Div if right.abs() < 0.0001 => left,
            Self::Div => left / right,
        }
    }
}

/// Official `createNodeFromStr`: `%key` is `key` and a numeric string is that number.
fn string_token(text: &str) -> Token {
    if let Some(key) = text.strip_prefix('%') {
        return Token::Key(key_hash(key));
    }
    match text.parse::<f32>() {
        Ok(value) if value.is_finite() => Token::Num(value),
        _ => Token::Key(key_hash(text)),
    }
}

fn float(number: &serde_json::Number) -> Result<f32, String> {
    number
        .as_f64()
        .map(|value| value as f32)
        .ok_or_else(|| format!("{number} is not a float"))
}

impl<'de> Deserialize<'de> for DynamicFloat {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Self::from_value(&value).map_err(D::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str) -> Result<DynamicFloat, serde_json::Error> {
        serde_json::from_str(json)
    }

    #[test]
    fn a_number_parses_as_a_constant() {
        assert_eq!(parse("1.5").unwrap(), DynamicFloat::Const(1.5));
        assert_eq!(parse("2").unwrap(), DynamicFloat::Const(2.0));
    }

    #[test]
    fn a_string_parses_as_a_key() {
        let key = parse(r#""Shotgun_HealAmount""#).unwrap();
        assert_eq!(key, DynamicFloat::Key(key_hash("Shotgun_HealAmount")));
    }

    #[test]
    fn a_percent_string_is_the_key_without_its_prefix() {
        let key = parse(r#""%GV_FuelSpeed""#).unwrap();
        assert_eq!(key, DynamicFloat::Key(key_hash("GV_FuelSpeed")));
        let expr = parse(r#"["%Ratio", 2, "MUL"]"#).unwrap();
        let ratio = key_hash("Ratio");
        assert_eq!(
            expr.eval(|key| if key == ratio { 0.5 } else { 0.0 }),
            Some(1.0)
        );
    }

    #[test]
    fn a_numeric_string_is_a_constant_as_official() {
        assert_eq!(parse(r#""12""#).unwrap(), DynamicFloat::Const(12.0));
        let expr = parse(r#"["1.5", 2, "MUL"]"#).unwrap();
        assert_eq!(expr.eval(|_| 0.0), Some(3.0));
    }

    #[test]
    fn an_array_parses_as_a_postfix_expression() {
        let expr = parse(r#"[0.2, "HealAmount", "MUL"]"#).unwrap();
        let tokens = [
            Token::Num(0.2),
            Token::Key(key_hash("HealAmount")),
            Token::Op(Op::Mul),
        ];
        assert_eq!(expr, DynamicFloat::Expr(tokens.into()));
    }

    #[test]
    fn a_token_that_is_no_number_or_name_fails_the_parse_of_that_value_only() {
        assert!(parse(r#"[1, {}, "ADD"]"#).is_err());
        assert!(parse("true").is_err());
        let good = parse(r#"[1, 2, "ADD"]"#).unwrap();
        assert_eq!(good.eval(|_| 0.0), Some(3.0));
    }

    #[test]
    fn an_upper_case_name_that_is_no_operator_is_a_key() {
        let expr = parse(r#"["CUR", "MAX", "DIV"]"#).unwrap();
        let (cur, max) = (key_hash("CUR"), key_hash("MAX"));
        let value = expr.eval(|key| match key {
            key if key == cur => 50.0,
            key if key == max => 200.0,
            _ => 0.0,
        });
        assert_eq!(value, Some(0.25));
    }

    #[test]
    fn heal_amount_expression_multiplies_point_two_by_the_key() {
        let expr = parse(r#"[0.2, "HealAmount", "MUL"]"#).unwrap();
        let heal = key_hash("HealAmount");
        let value = expr.eval(|key| if key == heal { 100.0 } else { 0.0 });
        assert_eq!(value, Some(20.0));
    }

    #[test]
    fn operators_take_the_earlier_value_first() {
        let expr = parse(r#"[10, 4, "SUB", 2, "DIV"]"#).unwrap();
        assert_eq!(expr.eval(|_| 0.0), Some(3.0));
    }

    #[test]
    fn dividing_by_almost_zero_keeps_the_dividend() {
        let expr = parse(r#"[6, 0.00001, "DIV"]"#).unwrap();
        assert_eq!(expr.eval(|_| 0.0), Some(6.0));
    }

    #[test]
    fn a_malformed_expression_is_none() {
        assert_eq!(parse(r#"[1, "MUL"]"#).unwrap().eval(|_| 0.0), None);
        assert_eq!(parse("[1, 2]").unwrap().eval(|_| 0.0), None);
        assert_eq!(parse("[]").unwrap().eval(|_| 0.0), None);
    }
}
