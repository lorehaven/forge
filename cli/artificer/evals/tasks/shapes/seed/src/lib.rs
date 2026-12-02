//! Simple 2D shapes.

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Circle(f64),
    Rect(f64, f64),
}

impl Shape {
    /// Area of the shape.
    pub fn area(&self) -> f64 {
        match self {
            Shape::Circle(r) => std::f64::consts::PI * r * r,
            Shape::Rect(w, h) => w * h,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas() {
        assert!((Shape::Circle(1.0).area() - std::f64::consts::PI).abs() < 1e-9);
        assert_eq!(Shape::Rect(2.0, 3.0).area(), 6.0);
    }
}
