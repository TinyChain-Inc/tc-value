//! Operations that create bounded TinyChain text.

#[cfg(feature = "render")]
use std::fmt;
#[cfg(feature = "render")]
use std::io::{self, Write};

#[cfg(feature = "render")]
use hr_id::Id;
#[cfg(feature = "render")]
use minijinja::{Environment, ErrorKind, UndefinedBehavior, Value as TemplateValue};
#[cfg(feature = "render")]
use number_general::Number;

#[cfg(feature = "render")]
use crate::Value;

const MAX_OUTPUT_BYTES: usize = 1024 * 1024;

// Compilation precedes fuel metering, so bound the template source separately.
#[cfg(feature = "render")]
const MAX_TEMPLATE_BYTES: usize = 64 * 1024;
// Enough for ordinary templates and a 1 MiB host response, with bounded intermediate work.
#[cfg(feature = "render")]
const RENDER_FUEL: u64 = 100_000;

/// TinyChain text operations on borrowed strings.
pub trait TCStringExt {
    /// Concatenate two strings if the result fits the text output limit.
    fn concat_checked(&self, right: &str) -> Option<String>;

    /// Render a bounded plain-text template with the supplied scalar values.
    #[cfg(feature = "render")]
    fn render<'a>(
        &self,
        params: impl IntoIterator<Item = (&'a Id, &'a Value)>,
    ) -> Result<String, RenderError>;
}

impl TCStringExt for str {
    fn concat_checked(&self, right: &str) -> Option<String> {
        let len = self.len().checked_add(right.len())?;
        (len <= MAX_OUTPUT_BYTES).then(|| [self, right].concat())
    }

    #[cfg(feature = "render")]
    fn render<'a>(
        &self,
        params: impl IntoIterator<Item = (&'a Id, &'a Value)>,
    ) -> Result<String, RenderError> {
        if self.len() > MAX_TEMPLATE_BYTES {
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
            .template_from_str(self)
            .map_err(|error| RenderError::Template(Box::new(error)))?;

        let mut output = Output(Vec::new());

        template
            .render_captured_to(TemplateValue::from_pairs(params), &mut output)
            .map_err(|error| {
                if error.kind() == ErrorKind::WriteFailure {
                    RenderError::OutputLimit(MAX_OUTPUT_BYTES)
                } else {
                    RenderError::Template(Box::new(error))
                }
            })?;

        // The template engine writes complete UTF-8 strings.
        Ok(String::from_utf8(output.0).expect("template output is UTF-8"))
    }
}

#[cfg(feature = "render")]
struct Output(Vec<u8>);

#[cfg(feature = "render")]
impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > MAX_OUTPUT_BYTES - self.0.len() {
            return Err(io::ErrorKind::FileTooLarge.into());
        }

        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A template could not be compiled or rendered within its limits.
#[cfg(feature = "render")]
#[derive(Debug)]
pub enum RenderError {
    Parameter(Id),
    SourceLimit(usize),
    OutputLimit(usize),
    Template(Box<dyn std::error::Error + Send + Sync>),
}

#[cfg(feature = "render")]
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

#[cfg(feature = "render")]
impl std::error::Error for RenderError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Template(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}
