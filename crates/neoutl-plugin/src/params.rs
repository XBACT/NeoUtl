use serde::{Deserialize, Serialize};

/// Describes a plugin parameter's metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParamDescriptor {
    pub name: String,
    pub label: String,
    pub param_type: ParamType,
    pub default: ParamValue,
    pub min: Option<ParamValue>,
    pub max: Option<ParamValue>,
    pub hint: String,
}

/// Parameter type enumeration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParamType {
    Double,
    Int,
    Bool,
    Color,
    Point2D,
    Choice,
    String,
    Group,
    Page,
}

/// Runtime parameter value.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ParamValue {
    Double(f64),
    Int(i64),
    Bool(bool),
    Color {
        r: f64,
        g: f64,
        b: f64,
        a: f64,
    },
    Point2D {
        x: f64,
        y: f64,
    },
    Choice(i32),
    String(String),
    /// No value (for group / page separators).
    None,
}

impl ParamValue {
    pub fn as_double(&self) -> Option<f64> {
        match self {
            Self::Double(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(v) => Some(*v),
            _ => None,
        }
    }
}
