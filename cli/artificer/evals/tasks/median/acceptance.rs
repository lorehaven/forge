use median::{mean, median, variance};

fn close(a: Option<f64>, b: f64) -> bool {
    a.is_some_and(|a| (a - b).abs() < 1e-9)
}

#[test]
fn existing_behaviour_is_kept() {
    assert_eq!(mean(&[1.0, 2.0, 3.0]), Some(2.0));
    assert_eq!(mean(&[]), None);
    assert_eq!(median(&[]), None);
}

#[test]
fn median_handles_even_and_unsorted_input() {
    assert!(close(median(&[3.0, 1.0, 2.0]), 2.0));
    assert!(close(median(&[4.0, 1.0, 3.0, 2.0]), 2.5));
    assert!(close(median(&[10.0, -2.0]), 4.0));
    assert!(close(median(&[7.0]), 7.0));
    assert!(close(median(&[5.0, 5.0, 1.0, 9.0, 9.0, 0.0]), 5.0));
}

#[test]
fn median_does_not_modify_the_input_and_ignores_nan() {
    let data = vec![3.0, 1.0, 2.0];
    let _ = median(&data);
    assert_eq!(data, vec![3.0, 1.0, 2.0]);
    assert!(close(median(&[f64::NAN, 1.0, 3.0]), 2.0));
    assert!(close(median(&[2.0, f64::NAN, 4.0, 6.0, f64::NAN]), 4.0));
    assert_eq!(median(&[f64::NAN, f64::NAN]), None);
}

#[test]
fn variance_is_the_population_variance() {
    assert!(close(variance(&[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]), 4.0));
    assert!(close(variance(&[3.0]), 0.0));
    assert_eq!(variance(&[]), None);
}
