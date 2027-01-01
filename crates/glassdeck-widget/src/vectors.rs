//! Points and sizes as scripts give and get them: Luau vectors, of which drawing uses x and y.

use mlua::{Value, Vector};

/// A point or size for a script: x and y, and 0 for the rest.
pub fn vector((x, y): (f32, f32)) -> Vector {
    Vector::new(x, y, 0.0, 0.0)
}

/// A vector's x and y.
pub fn xy(value: &Value) -> Result<(f32, f32), String> {
    match value {
        Value::Vector(v) => finite((v.x(), v.y())),
        other => Err(format!("give it a vector, such as vector.create(x, y), not a {}", other.type_name())),
    }
}

/// A vector's x and y, or one number for both.
pub fn xy_or_both(value: &Value) -> Result<(f32, f32), String> {
    match value {
        Value::Integer(n) => finite((*n as f32, *n as f32)),
        Value::Number(n) => finite((*n as f32, *n as f32)),
        Value::Vector(v) => finite((v.x(), v.y())),
        other => Err(format!("give it a number or a vector, such as vector.create(x, y), not a {}", other.type_name())),
    }
}

fn finite((x, y): (f32, f32)) -> Result<(f32, f32), String> {
    if x.is_finite() && y.is_finite() { Ok((x, y)) } else { Err(format!("({x}, {y}) isn't a valid point: both numbers must be finite")) }
}

/// Where a box of `size` goes so that its `pivot` (0 its top-left, 1 its bottom-right) sits at `offset`.
pub fn top_left(offset: (f32, f32), pivot: (f32, f32), size: (f32, f32)) -> (f32, f32) {
    (offset.0 - pivot.0 * size.0, offset.1 - pivot.1 * size.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pivot_puts_that_point_of_the_box_at_the_offset() {
        assert_eq!(top_left((100.0, 50.0), (0.0, 0.0), (40.0, 20.0)), (100.0, 50.0));
        assert_eq!(top_left((100.0, 50.0), (0.5, 0.5), (40.0, 20.0)), (80.0, 40.0));
        assert_eq!(top_left((100.0, 50.0), (1.0, 0.0), (40.0, 20.0)), (60.0, 50.0));
    }

    #[test]
    fn points_are_vectors_and_sizes_may_be_one_number() {
        let v = Value::Vector(vector((3.0, 4.0)));
        assert_eq!(xy(&v), Ok((3.0, 4.0)));
        assert!(xy(&Value::Number(3.0)).is_err());
        assert_eq!(xy_or_both(&Value::Number(3.0)), Ok((3.0, 3.0)));
        assert_eq!(xy_or_both(&Value::Integer(2)), Ok((2.0, 2.0)));
        assert_eq!(xy_or_both(&v), Ok((3.0, 4.0)));
        assert!(xy_or_both(&Value::Number(f64::NAN)).is_err());
        assert!(xy(&Value::Vector(Vector::new(f32::INFINITY, 0.0, 0.0, 0.0))).is_err());
    }
}
