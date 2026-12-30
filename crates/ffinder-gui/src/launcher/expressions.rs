//! Bounded local arithmetic and unit conversion evaluator for `=` queries in
//! the compact launcher (ADR 0017). Zero code evaluation, zero IPC, zero
//! external process execution, and never persisted to history.

pub const MAX_EXPR_BYTES: usize = 256;
pub const MAX_EXPR_DEPTH: usize = 16;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpressionResult {
    pub display: String,
    pub approximate: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Dimension {
    Bytes,
    Length,
    Mass,
}

/// Case-sensitive unit lookup matching ADR 0017 exact table.
fn lookup_unit(unit: &str) -> Option<(Dimension, f64)> {
    Some(match unit {
        "B" => (Dimension::Bytes, 1.0),
        "kB" => (Dimension::Bytes, 1_000.0),
        "MB" => (Dimension::Bytes, 1_000_000.0),
        "GB" => (Dimension::Bytes, 1_000_000_000.0),
        "KiB" => (Dimension::Bytes, 1_024.0),
        "MiB" => (Dimension::Bytes, 1_048_576.0),
        "GiB" => (Dimension::Bytes, 1_073_741_824.0),
        "mm" => (Dimension::Length, 0.001),
        "cm" => (Dimension::Length, 0.01),
        "m" => (Dimension::Length, 1.0),
        "km" => (Dimension::Length, 1_000.0),
        "g" => (Dimension::Mass, 0.001),
        "kg" => (Dimension::Mass, 1.0),
        _ => return None,
    })
}

/// Returns `true` when raw input must be captured strictly locally as a
/// calculation/conversion (never dispatched to IPC, apps, or recents).
#[must_use]
pub fn is_expression_input(raw: &str) -> bool {
    raw.trim_start().starts_with('=')
}

/// Formats a finite `f64` to at most 12 significant decimal digits, normalizing
/// `-0` to `0` and flagging rounding with `approximate = true`.
fn format_sig12(mut value: f64) -> Result<(String, bool), &'static str> {
    if !value.is_finite() {
        return Err("Result is not finite.");
    }
    if value == 0.0 {
        return Ok(("0".into(), false));
    }
    let neg = value < 0.0;
    value = value.abs();
    // Compute 12 significant decimal digits using decimal scaling.
    let exp = value.log10().floor() as i32;
    let rounded = if exp >= 11 {
        let scale = 10f64.powi(exp - 11);
        (value / scale).round() * scale
    } else if exp >= -295 {
        let scale = 10f64.powi(11 - exp);
        (value * scale).round() / scale
    } else {
        value
    };
    if !rounded.is_finite() {
        return Err("Result overflowed.");
    }
    let mut approx = ((rounded - value).abs() / value) > 1e-14;
    let text = if (-6..12).contains(&exp) {
        let decimals = if exp >= 11 {
            0usize
        } else {
            (11 - exp).clamp(0, 17) as usize
        };
        let raw = format!("{rounded:.decimals$}");
        if raw.contains('.') {
            raw.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            raw
        }
    } else {
        let sci = format!("{rounded:.11e}");
        if let Ok(parsed) = sci.parse::<f64>()
            && ((parsed - value).abs() / value) > 1e-14
        {
            approx = true;
        }
        sci
    };
    let signed = if neg && text != "0" {
        format!("-{text}")
    } else {
        text
    };
    Ok((signed, approx))
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_expr(&mut self) -> Result<f64, &'static str> {
        let mut left = self.parse_term()?;
        while let Some(op @ (b'+' | b'-')) = self.peek() {
            self.pos += 1;
            let right = self.parse_term()?;
            left = if op == b'+' {
                left + right
            } else {
                left - right
            };
            if !left.is_finite() {
                return Err("Arithmetic overflow.");
            }
        }
        Ok(left)
    }

    fn parse_term(&mut self) -> Result<f64, &'static str> {
        let mut left = self.parse_unary()?;
        while let Some(op @ (b'*' | b'/')) = self.peek() {
            self.pos += 1;
            let right = self.parse_unary()?;
            if op == b'/' {
                if right == 0.0 {
                    return Err("Division by zero.");
                }
                left /= right;
            } else {
                left *= right;
            }
            if !left.is_finite() {
                return Err("Arithmetic overflow.");
            }
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<f64, &'static str> {
        if self.peek() == Some(b'-') {
            self.pos += 1;
            self.depth += 1;
            if self.depth > MAX_EXPR_DEPTH {
                return Err("Expression nesting exceeds limit (16).");
            }
            let val = self.parse_unary()?;
            self.depth -= 1;
            return Ok(-val);
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<f64, &'static str> {
        match self.peek() {
            Some(b'(') => {
                self.depth += 1;
                if self.depth > MAX_EXPR_DEPTH {
                    return Err("Expression nesting exceeds limit (16).");
                }
                self.pos += 1;
                let val = self.parse_expr()?;
                if self.peek() != Some(b')') {
                    return Err("Unmatched parenthesis.");
                }
                self.pos += 1;
                self.depth -= 1;
                Ok(val)
            }
            Some(b'0'..=b'9' | b'.') => self.parse_number(),
            _ => Err("Unsupported expression syntax."),
        }
    }

    fn parse_number(&mut self) -> Result<f64, &'static str> {
        self.skip_ws();
        let start = self.pos;
        let mut seen_dot = false;
        let mut seen_digit = false;
        while let Some(&b) = self.bytes.get(self.pos) {
            if b.is_ascii_digit() {
                seen_digit = true;
                self.pos += 1;
            } else if b == b'.' && !seen_dot {
                seen_dot = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        if !seen_digit {
            return Err("Invalid number.");
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| "Invalid number encoding.")?;
        let val = s.parse::<f64>().map_err(|_| "Invalid decimal number.")?;
        if !val.is_finite() {
            return Err("Number is out of range.");
        }
        Ok(val)
    }
}

/// Evaluates a leading-`=` arithmetic expression or single `value unit in unit`
/// conversion strictly locally within 256 bytes and 16 nesting levels.
pub fn evaluate_expression(raw: &str) -> Result<ExpressionResult, &'static str> {
    if raw.len() > MAX_EXPR_BYTES {
        return Err("Expression exceeds the 256-byte limit.");
    }
    let trimmed = raw.trim();
    let Some(body) = trimmed.strip_prefix('=') else {
        return Err("Expression must start with '='.");
    };
    let body = body.trim();
    if body.is_empty() {
        return Err("Enter an expression after '='.");
    }
    if !body.is_ascii() {
        return Err("Only ASCII decimal numbers, operators, and unit names are supported.");
    }
    // Check single `value unit in unit` conversion form first.
    let parts: Vec<&str> = body.split_whitespace().collect();
    if parts.len() == 4 && parts[2] == "in" {
        let num_str_in = parts[0];
        let (neg, digits) = match num_str_in.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, num_str_in),
        };
        let mut num_parser = Parser {
            bytes: digits.as_bytes(),
            pos: 0,
            depth: 0,
        };
        let mag = num_parser.parse_number()?;
        if num_parser.pos != digits.len() {
            return Err("Invalid conversion value.");
        }
        let value = if neg { -mag } else { mag };
        let Some((from_dim, from_factor)) = lookup_unit(parts[1]) else {
            return Err("Unknown source unit.");
        };
        let Some((to_dim, to_factor)) = lookup_unit(parts[3]) else {
            return Err("Unknown target unit.");
        };
        if from_dim != to_dim {
            return Err("Incompatible unit dimensions.");
        }
        let ratio = from_factor / to_factor;
        let converted = value * ratio;
        if !converted.is_finite() || (value != 0.0 && converted == 0.0) {
            return Err("Converted value is out of range.");
        }
        let (num_str, approx) = format_sig12(converted)?;
        let prefix = if approx { "≈ " } else { "" };
        return Ok(ExpressionResult {
            display: format!("{prefix}{num_str} {}", parts[3]),
            approximate: approx,
        });
    }
    let mut parser = Parser {
        bytes: body.as_bytes(),
        pos: 0,
        depth: 0,
    };
    let value = parser.parse_expr()?;
    parser.skip_ws();
    if parser.pos != body.len() {
        return Err("Unsupported expression syntax.");
    }
    let (num_str, approx) = format_sig12(value)?;
    let display = if approx {
        format!("≈ {num_str}")
    } else {
        num_str
    };
    Ok(ExpressionResult {
        display,
        approximate: approx,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_is_bounded() {
        assert!(is_expression_input("= 1 + 1"));
        assert!(is_expression_input("   =invalid"));
        assert!(!is_expression_input("report = 1"));

        assert_eq!(evaluate_expression("= (12 + 8) * 3").unwrap().display, "60");
        assert_eq!(evaluate_expression("= -5 + 5").unwrap().display, "0");
        assert_eq!(evaluate_expression("= -0").unwrap().display, "0");
        assert_eq!(evaluate_expression("= 2 * -3").unwrap().display, "-6");
        assert_eq!(
            evaluate_expression("= 2 GiB in MiB").unwrap().display,
            "2048 MiB"
        );
        assert_eq!(
            evaluate_expression("= 1.5 km in m").unwrap().display,
            "1500 m"
        );
        assert_eq!(
            evaluate_expression("= 2500 g in kg").unwrap().display,
            "2.5 kg"
        );
        assert_eq!(
            evaluate_expression("= 1 GB in MB").unwrap().display,
            "1000 MB"
        );

        // Repeating decimal marked approximate at 12 significant digits.
        let third = evaluate_expression("= 1 / 3").unwrap();
        assert!(third.approximate);
        assert!(third.display.starts_with("≈ 0.333333333333"));
        let tiny = evaluate_expression("= 1 / 10000000000000000").unwrap();
        assert_ne!(tiny.display, "0");

        // Case-sensitive units and mismatched dimensions rejected.
        assert!(evaluate_expression("= 2 gib in mib").is_err());
        assert!(evaluate_expression("= 2 kg in m").is_err());
        assert!(evaluate_expression("= 1 / 0").is_err());
        assert!(evaluate_expression("= 1e999999").is_err());
        assert!(evaluate_expression("= cmd.exe").is_err());
        assert!(evaluate_expression("= (1+2) km in m").is_err());
        assert!(evaluate_expression(&format!("= 1{}", " ".repeat(260))).is_err());
        assert!(evaluate_expression(&format!("= {}", "1+".repeat(130))).is_err());

        // Nesting > 16 rejected.
        let deep = format!("={}1{}", "(".repeat(17), ")".repeat(17));
        assert!(evaluate_expression(&deep).is_err());

        // Deterministic bounded fuzz batch (2,000 inputs) never panics or runs processes.
        let alphabet = b"0123456789+-*/().= GiBkm\t";
        let mut seed = 0x51A7_E93D_1234_5678u64;
        for _ in 0..2_000 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let len = ((seed >> 32) as usize) % 48;
            let mut s = String::from("=");
            for _ in 0..len {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                let idx = ((seed >> 40) as usize) % alphabet.len();
                s.push(alphabet[idx] as char);
            }
            let _ = evaluate_expression(&s);
        }
    }
}
