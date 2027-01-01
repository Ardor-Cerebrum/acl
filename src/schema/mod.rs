//! Offline ACL 1 operation discovery. Module capabilities are deliberately
//! separate from language signatures: e.g. preview_png is not an ACL call.
use crate::{Diagnostic, Domain, ModuleInfo};
use serde::Serialize;

#[cfg(feature = "electronics")]
pub(crate) mod electronics;
#[cfg(feature = "brep")]
pub(crate) mod mechanics;

/// Version of the serialized signature format, not the ACL language version.
pub const OPERATION_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Argument {
    pub name: &'static str,
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub unit: Option<&'static str>,
    pub required: bool,
    /// ACL expression or prose for a context-dependent default.
    #[serde(rename = "default")]
    pub default_value: Option<&'static str>,
    #[serde(skip_serializing_if = "slice_empty")]
    pub choices: &'static [&'static str],
}

fn slice_empty(values: &&[&str]) -> bool {
    values.is_empty()
}

impl Argument {
    const fn new(
        name: &'static str,
        kind: &'static str,
        unit: Option<&'static str>,
        required: bool,
        default_value: Option<&'static str>,
    ) -> Self {
        Self {
            name,
            kind,
            unit,
            required,
            default_value,
            choices: &[],
        }
    }

    const fn choices(mut self, choices: &'static [&'static str]) -> Self {
        self.choices = choices;
        self
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct OperationSignature {
    pub operation: &'static str,
    /// Disambiguates overloads of the same name.
    pub variant: &'static str,
    pub context: &'static str,
    pub result: &'static str,
    pub positional: &'static [Argument],
    pub min_positional: usize,
    pub max_positional: usize,
    pub named: &'static [Argument],
    /// Additional semantic constraints are still enforced by the compiler.
    pub constraints: &'static str,
    /// An ACL 1 snippet in the stated context.
    pub example: &'static str,
}

/// A module's authored language signatures, with its build-specific capabilities.
#[derive(Debug, Serialize)]
pub struct OperationSchema {
    pub schema_version: u32,
    pub dialect: &'static str,
    pub module: &'static str,
    pub capabilities: &'static [&'static str],
    pub checks: &'static [&'static str],
    pub operations: Vec<&'static OperationSignature>,
}

// Operation names are ASCII. Count a swapped neighbouring pair as one typo.
fn edit_distance(input: &str, name: &str) -> usize {
    let mut previous: Vec<_> = (0..=name.len()).collect();
    let mut older = previous.clone();
    let mut row = previous.clone();
    for (i, a) in input.bytes().enumerate() {
        row[0] = i + 1;
        for (j, b) in name.bytes().enumerate() {
            row[j + 1] = (previous[j] + usize::from(a != b))
                .min(previous[j + 1] + 1)
                .min(row[j] + 1);
            if i > 0 && j > 0 && a == name.as_bytes()[j - 1] && b == input.as_bytes()[i - 1] {
                row[j + 1] = row[j + 1].min(older[j - 1] + 1);
            }
        }
        std::mem::swap(&mut older, &mut previous);
        std::mem::swap(&mut previous, &mut row);
    }
    previous[name.len()]
}

impl ModuleInfo {
    /// Return signatures for ACL 1 in this linked module. A filtered schema
    /// retains all overloads. An unknown name yields the closest matches.
    pub fn operation_schema(&self, operation: Option<&str>) -> Result<OperationSchema, Diagnostic> {
        let all: &'static [&'static OperationSignature] = match self.domain {
            #[cfg(feature = "brep")]
            Domain::Mechanics => mechanics::OPERATIONS,
            #[cfg(feature = "electronics")]
            Domain::Electronics => electronics::OPERATIONS,
        };
        let operations: Vec<_> = all
            .iter()
            .copied()
            .filter(|s| operation.is_none_or(|name| s.operation == name))
            .collect();
        if let Some(query) = operation
            && operations.is_empty()
        {
            let mut names: Vec<_> = all.iter().map(|s| s.operation).collect();
            names.sort_unstable();
            names.dedup();
            // Rank before the shared limit on diagnostic choices.
            names.sort_by_cached_key(|name| edit_distance(query, name));
            return Err(
                Diagnostic::new(format!("unknown operation '{query}' in {}", self.name))
                    .choices(names),
            );
        }
        Ok(OperationSchema {
            schema_version: OPERATION_SCHEMA_VERSION,
            dialect: "acl 1",
            module: self.name,
            capabilities: self.operations,
            checks: self.checks,
            operations,
        })
    }
}

macro_rules! req {
    ($name:literal, $kind:literal) => {
        $crate::schema::Argument::new($name, $kind, None, true, None)
    };
    ($name:literal, $kind:literal, $unit:literal) => {
        $crate::schema::Argument::new($name, $kind, Some($unit), true, None)
    };
}
macro_rules! opt {
    ($name:literal, $kind:literal, $default:expr) => {
        $crate::schema::Argument::new($name, $kind, None, false, $default)
    };
    ($name:literal, $kind:literal, $unit:literal, $default:expr) => {
        $crate::schema::Argument::new($name, $kind, Some($unit), false, $default)
    };
}
macro_rules! sig {
    ($id:ident, $name:literal, $variant:literal, $context:literal, $result:literal,
     $min:literal, $max:literal, [$($pos:expr),* $(,)?], [$($named:expr),* $(,)?],
     $constraints:literal, $example:literal) => {
        pub(crate) const $id: $crate::schema::OperationSignature = $crate::schema::OperationSignature {
            operation:$name, variant:$variant, context:$context, result:$result, positional:&[$($pos),*],
            min_positional:$min, max_positional:$max, named:&[$($named),*], constraints:$constraints, example:$example,
        };
    }
}
use {opt, req, sig};
