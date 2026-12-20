//! The types that can cross to a Rattle port: scalars, and flat lists of them.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub enum Type {
    Bool,
    /// A 64-bit signed integer in the port, whatever the original's integers hold.
    Int,
    Float,
    Str,
    List(Box<Type>),
    Unit,
}

impl Type {
    /// The spelling in manifests and in the driver protocol.
    pub fn protocol(&self) -> String {
        match self {
            Type::Bool => "bool".into(),
            Type::Int => "int".into(),
            Type::Float => "float".into(),
            Type::Str => "string".into(),
            Type::List(element) => format!("list<{}>", element.protocol()),
            Type::Unit => "unit".into(),
        }
    }

    /// The Rattle type of a value. A parameter takes strings as `&str`; see [`Type::parameter`].
    pub fn rattle(&self) -> String {
        match self {
            Type::Bool => "bool".into(),
            Type::Int => "i64".into(),
            Type::Float => "f64".into(),
            Type::Str => "String".into(),
            Type::List(element) => format!("Vec<{}>", element.rattle()),
            Type::Unit => "()".into(),
        }
    }

    pub fn parameter(&self) -> String {
        match self {
            Type::Str => "&str".into(),
            other => other.rattle(),
        }
    }

    pub fn list_of(element: Type) -> Result<Type, String> {
        match element {
            Type::List(_) => Err("a list of lists can't cross; flat lists of scalars can".into()),
            Type::Unit => Err("a list of nothing has no meaning".into()),
            scalar => Ok(Type::List(Box::new(scalar))),
        }
    }
}

impl From<Type> for String {
    fn from(t: Type) -> String {
        t.protocol()
    }
}

impl TryFrom<String> for Type {
    type Error = String;

    fn try_from(text: String) -> Result<Type, String> {
        if let Some(inner) = text.strip_prefix("list<").and_then(|t| t.strip_suffix('>')) {
            return Type::list_of(Type::try_from(inner.to_string())?);
        }
        Ok(match text.as_str() {
            "bool" => Type::Bool,
            "int" => Type::Int,
            "float" => Type::Float,
            "string" => Type::Str,
            "unit" => Type::Unit,
            _ => return Err(format!("`{text}` is no type of the driver protocol")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_read_back_and_lists_stay_flat() {
        for name in [
            "bool",
            "int",
            "float",
            "string",
            "unit",
            "list<int>",
            "list<string>",
        ] {
            assert_eq!(Type::try_from(name.to_string()).unwrap().protocol(), name);
        }
        for bad in ["list<list<int>>", "list<unit>", "bytes", ""] {
            assert!(Type::try_from(bad.to_string()).is_err(), "{bad}");
        }
    }
}
