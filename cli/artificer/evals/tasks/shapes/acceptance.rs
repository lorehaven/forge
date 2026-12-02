use shapes::Shape;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn existing_behaviour_is_kept() {
    assert!(close(Shape::Circle(1.0).area(), std::f64::consts::PI));
    assert!(close(Shape::Rect(2.0, 3.0).area(), 6.0));
}

#[test]
fn triangle_area_uses_herons_formula() {
    assert!(close(Shape::Triangle(3.0, 4.0, 5.0).area(), 6.0));
    assert!(close(Shape::Triangle(5.0, 5.0, 6.0).area(), 12.0));
}

#[test]
fn perimeters() {
    assert!(close(Shape::Circle(2.0).perimeter(), 4.0 * std::f64::consts::PI));
    assert!(close(Shape::Rect(2.0, 3.0).perimeter(), 10.0));
    assert!(close(Shape::Triangle(3.0, 4.0, 5.0).perimeter(), 12.0));
}

#[test]
fn scaling() {
    assert_eq!(Shape::Circle(1.5).scale(2.0), Shape::Circle(3.0));
    assert_eq!(Shape::Rect(1.0, 2.0).scale(3.0), Shape::Rect(3.0, 6.0));
    assert_eq!(Shape::Triangle(3.0, 4.0, 5.0).scale(0.5), Shape::Triangle(1.5, 2.0, 2.5));
    assert!(close(Shape::Rect(1.0, 2.0).scale(3.0).area(), 18.0));
}
