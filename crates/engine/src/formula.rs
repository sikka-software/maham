//! A small arithmetic evaluator for Formula custom fields.
//!
//! Expressions reference other custom fields by id in braces, for example
//! `{estimate} * {rate} + 1`. Supported operators are `+ - * / %` with the
//! usual precedence, parentheses, and unary minus. Field references resolve
//! through the caller's numeric lookup; a missing or non-numeric reference
//! makes the whole formula evaluate to `None` rather than guessing zero.

/// Why a formula expression could not be parsed or validated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormulaError {
    Empty,
    UnexpectedToken(String),
    UnexpectedEnd,
    UnclosedReference,
    UnclosedParen,
    UnknownField(String),
    TrailingCharacters(String),
}

impl FormulaError {
    pub fn message(&self) -> String {
        match self {
            FormulaError::Empty => "Enter a formula, for example {estimate} * {rate}.".to_owned(),
            FormulaError::UnexpectedToken(token) => {
                format!("Unexpected '{token}' in the formula.")
            }
            FormulaError::UnexpectedEnd => "The formula ends unexpectedly.".to_owned(),
            FormulaError::UnclosedReference => {
                "A field reference is missing its closing '}'.".to_owned()
            }
            FormulaError::UnclosedParen => "A parenthesis is missing its closing ')'.".to_owned(),
            FormulaError::UnknownField(field) => format!("Unknown field '{field}'."),
            FormulaError::TrailingCharacters(rest) => {
                format!("Unexpected '{rest}' after the formula.")
            }
        }
    }
}

impl std::fmt::Display for FormulaError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message())
    }
}

impl std::error::Error for FormulaError {}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    FieldRef(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    LParen,
    RParen,
}

fn tokenize(input: &str) -> Result<Vec<Token>, FormulaError> {
    let chars: Vec<char> = input.chars().collect();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        match ch {
            c if c.is_whitespace() => index += 1,
            '+' => {
                tokens.push(Token::Plus);
                index += 1;
            }
            '-' => {
                tokens.push(Token::Minus);
                index += 1;
            }
            '*' => {
                tokens.push(Token::Star);
                index += 1;
            }
            '/' => {
                tokens.push(Token::Slash);
                index += 1;
            }
            '%' => {
                tokens.push(Token::Percent);
                index += 1;
            }
            '(' => {
                tokens.push(Token::LParen);
                index += 1;
            }
            ')' => {
                tokens.push(Token::RParen);
                index += 1;
            }
            '{' => {
                let start = index + 1;
                let mut end = start;
                while end < chars.len() && chars[end] != '}' {
                    end += 1;
                }
                if end >= chars.len() {
                    return Err(FormulaError::UnclosedReference);
                }
                let name: String = chars[start..end]
                    .iter()
                    .collect::<String>()
                    .trim()
                    .to_owned();
                if name.is_empty() {
                    return Err(FormulaError::UnexpectedToken("{}".to_owned()));
                }
                tokens.push(Token::FieldRef(name));
                index = end + 1;
            }
            c if c.is_ascii_digit() || c == '.' => {
                let start = index;
                let mut seen_dot = c == '.';
                index += 1;
                while index < chars.len()
                    && (chars[index].is_ascii_digit() || (chars[index] == '.' && !seen_dot))
                {
                    if chars[index] == '.' {
                        seen_dot = true;
                    }
                    index += 1;
                }
                let text: String = chars[start..index].iter().collect();
                let number = text
                    .parse::<f64>()
                    .map_err(|_| FormulaError::UnexpectedToken(text.clone()))?;
                tokens.push(Token::Number(number));
            }
            other => return Err(FormulaError::UnexpectedToken(other.to_string())),
        }
    }
    Ok(tokens)
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&'a Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<&'a Token> {
        let token = self.tokens.get(self.pos);
        if token.is_some() {
            self.pos += 1;
        }
        token
    }

    fn parse_expr(
        &mut self,
        lookup: &dyn Fn(&str) -> Option<f64>,
    ) -> Result<Option<f64>, FormulaError> {
        let mut value = self.parse_term(lookup)?;
        loop {
            match self.peek() {
                Some(Token::Plus) => {
                    self.next();
                    value = combine(value, self.parse_term(lookup)?, |a, b| a + b);
                }
                Some(Token::Minus) => {
                    self.next();
                    value = combine(value, self.parse_term(lookup)?, |a, b| a - b);
                }
                _ => return Ok(value),
            }
        }
    }

    fn parse_term(
        &mut self,
        lookup: &dyn Fn(&str) -> Option<f64>,
    ) -> Result<Option<f64>, FormulaError> {
        let mut value = self.parse_factor(lookup)?;
        loop {
            match self.peek() {
                Some(Token::Star) => {
                    self.next();
                    value = combine(value, self.parse_factor(lookup)?, |a, b| a * b);
                }
                Some(Token::Slash) => {
                    self.next();
                    let divisor = self.parse_factor(lookup)?;
                    value = match (value, divisor) {
                        (Some(a), Some(b)) if b != 0.0 => Some(a / b),
                        _ => None,
                    };
                }
                Some(Token::Percent) => {
                    self.next();
                    let divisor = self.parse_factor(lookup)?;
                    value = match (value, divisor) {
                        (Some(a), Some(b)) if b != 0.0 => Some(a % b),
                        _ => None,
                    };
                }
                _ => return Ok(value),
            }
        }
    }

    fn parse_factor(
        &mut self,
        lookup: &dyn Fn(&str) -> Option<f64>,
    ) -> Result<Option<f64>, FormulaError> {
        match self.next() {
            Some(Token::Number(number)) => Ok(Some(*number)),
            Some(Token::FieldRef(name)) => Ok(lookup(name)),
            Some(Token::Minus) => Ok(self.parse_factor(lookup)?.map(|value| -value)),
            Some(Token::LParen) => {
                let value = self.parse_expr(lookup)?;
                match self.next() {
                    Some(Token::RParen) => Ok(value),
                    _ => Err(FormulaError::UnclosedParen),
                }
            }
            Some(Token::Plus) => self.parse_factor(lookup),
            Some(token) => Err(FormulaError::UnexpectedToken(token_text(token))),
            None => Err(FormulaError::UnexpectedEnd),
        }
    }
}

fn token_text(token: &Token) -> String {
    match token {
        Token::Number(number) => number.to_string(),
        Token::FieldRef(name) => format!("{{{name}}}"),
        Token::Plus => "+".to_owned(),
        Token::Minus => "-".to_owned(),
        Token::Star => "*".to_owned(),
        Token::Slash => "/".to_owned(),
        Token::Percent => "%".to_owned(),
        Token::LParen => "(".to_owned(),
        Token::RParen => ")".to_owned(),
    }
}

fn combine(left: Option<f64>, right: Option<f64>, op: impl Fn(f64, f64) -> f64) -> Option<f64> {
    match (left, right) {
        (Some(a), Some(b)) => Some(op(a, b)).filter(|value| value.is_finite()),
        _ => None,
    }
}

/// Field references used by `expression`, in first-use order, de-duplicated.
/// Returns an empty list for unparseable input.
pub fn references(expression: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    if let Ok(tokens) = tokenize(expression) {
        for token in tokens {
            if let Token::FieldRef(name) = token {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
    }
    names
}

/// Parses and evaluates `expression`. `lookup` resolves a field reference id
/// to a numeric value; any unresolved reference yields `None`.
pub fn evaluate(
    expression: &str,
    lookup: &dyn Fn(&str) -> Option<f64>,
) -> Result<Option<f64>, FormulaError> {
    let tokens = tokenize(expression)?;
    if tokens.is_empty() {
        return Err(FormulaError::Empty);
    }
    let mut parser = Parser {
        tokens: &tokens,
        pos: 0,
    };
    let value = parser.parse_expr(lookup)?;
    if let Some(token) = parser.peek() {
        return Err(FormulaError::TrailingCharacters(token_text(token)));
    }
    Ok(value.filter(|value| value.is_finite()))
}

/// Validates `expression` syntactically and checks every field reference
/// resolves through `known`. A dummy lookup of `Some(0)` runs the parser.
pub fn validate(expression: &str, known: &dyn Fn(&str) -> bool) -> Result<(), FormulaError> {
    let tokens = tokenize(expression)?;
    if tokens.is_empty() {
        return Err(FormulaError::Empty);
    }
    for token in &tokens {
        if let Token::FieldRef(name) = token {
            if !known(name) {
                return Err(FormulaError::UnknownField(name.clone()));
            }
        }
    }
    let mut parser = Parser {
        tokens: &tokens,
        pos: 0,
    };
    let _ = parser.parse_expr(&|_| Some(0.0))?;
    if let Some(token) = parser.peek() {
        return Err(FormulaError::TrailingCharacters(token_text(token)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(name: &str) -> Option<f64> {
        match name {
            "estimate" => Some(4.0),
            "rate" => Some(2.5),
            _ => None,
        }
    }

    #[test]
    fn evaluates_precedence_parens_and_refs() {
        assert_eq!(
            evaluate("{estimate} * {rate} + 1", &lookup).unwrap(),
            Some(11.0)
        );
        assert_eq!(
            evaluate("({estimate} + {rate}) * 2", &lookup).unwrap(),
            Some(13.0)
        );
        assert_eq!(evaluate("-{estimate} / 2", &lookup).unwrap(), Some(-2.0));
        assert_eq!(evaluate("{estimate} % 3", &lookup).unwrap(), Some(1.0));
    }

    #[test]
    fn missing_refs_and_div_zero_are_none() {
        assert_eq!(evaluate("{missing} + 1", &lookup).unwrap(), None);
        assert_eq!(evaluate("1 / 0", &lookup).unwrap(), None);
        assert_eq!(
            evaluate("{estimate} / ({rate} - {rate})", &lookup).unwrap(),
            None
        );
    }

    #[test]
    fn validation_rejects_bad_syntax_and_unknown_fields() {
        assert!(validate("{estimate} * 2", &|name| name == "estimate").is_ok());
        assert_eq!(
            validate("{nope} * 2", &|name| name == "estimate"),
            Err(FormulaError::UnknownField("nope".to_owned()))
        );
        assert!(validate("{estimate} *", &|_| true).is_err());
        assert!(validate("({estimate}", &|_| true).is_err());
        assert!(validate("", &|_| true).is_err());
        assert!(validate("{estimate", &|_| true).is_err());
        assert!(validate("{estimate} rate", &|_| true).is_err());
    }
}
