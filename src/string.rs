//! Bounded plain-text templates for TinyChain strings.

use std::fmt;
use std::io::{self, Write};

use hr_id::Id;
use minijinja::{Environment, ErrorKind, UndefinedBehavior, Value as TemplateValue};
use number_general::Number;

use crate::Value;

// Compilation precedes fuel metering, so bound the template source separately.
const MAX_TEMPLATE_BYTES: usize = 64 * 1024;
// Enough for ordinary templates and a 1 MiB host response, with bounded intermediate work.
const RENDER_FUEL: u64 = 100_000;

/// Render a plain-text template up to the caller's UTF-8 output byte limit.
pub fn render<'a>(
    template: &str,
    params: impl IntoIterator<Item = (&'a Id, &'a Value)>,
    max_bytes: usize,
) -> Result<String, RenderError> {
    if template.len() > MAX_TEMPLATE_BYTES {
        return Err(RenderError::SourceLimit(MAX_TEMPLATE_BYTES));
    }

    let params = params
        .into_iter()
        .map(|(name, value)| {
            let value = match value {
                Value::String(text) => TemplateValue::from(text.as_str()),
                Value::Link(link) => TemplateValue::from(link.to_string()),
                Value::Number(Number::Bool(value)) => TemplateValue::from(bool::from(value)),
                Value::Number(Number::Int(value)) => TemplateValue::from(i64::from(*value)),
                Value::Number(Number::UInt(value)) => TemplateValue::from(u64::from(*value)),
                Value::Number(Number::Float(value)) => TemplateValue::from(f64::from(*value)),
                Value::Number(Number::Complex(value)) => TemplateValue::from(value.to_string()),
                _ => return Err(RenderError::Parameter(name.clone())),
            };

            Ok((name.as_str(), value))
        })
        .collect::<Result<Vec<_>, _>>()?;

    let mut env = Environment::empty();
    env.set_undefined_behavior(UndefinedBehavior::Strict);
    env.set_fuel(Some(RENDER_FUEL));
    let template = env
        .template_from_str(template)
        .map_err(|error| RenderError::Template(Box::new(error)))?;

    let mut output = Output {
        bytes: Vec::new(),
        limit: max_bytes,
    };

    template
        .render_captured_to(TemplateValue::from_pairs(params), &mut output)
        .map_err(|error| {
            if error.kind() == ErrorKind::WriteFailure {
                RenderError::OutputLimit(max_bytes)
            } else {
                RenderError::Template(Box::new(error))
            }
        })?;

    // The template engine writes complete UTF-8 strings.
    Ok(String::from_utf8(output.bytes).expect("template output is UTF-8"))
}

struct Output {
    bytes: Vec<u8>,
    limit: usize,
}

impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.limit - self.bytes.len() {
            return Err(io::ErrorKind::FileTooLarge.into());
        }

        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A template could not be compiled or rendered within its limits.
#[derive(Debug)]
pub enum RenderError {
    Parameter(Id),
    SourceLimit(usize),
    OutputLimit(usize),
    Template(Box<dyn std::error::Error + Send + Sync>),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parameter(name) => write!(f, "cannot render parameter {name} as text"),
            Self::SourceLimit(limit) => write!(f, "template exceeds {limit} bytes"),
            Self::OutputLimit(limit) => write!(f, "rendered text exceeds {limit} bytes"),
            Self::Template(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for RenderError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Template(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}
