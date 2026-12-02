use matrix::Matrix;

fn m(r: usize, c: usize, d: &[f64]) -> Matrix {
    Matrix::new(r, c, d.to_vec()).unwrap()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn construction() {
    assert!(Matrix::new(0, 2, vec![]).is_err());
    assert!(Matrix::new(2, 0, vec![]).is_err());
    assert!(Matrix::new(2, 2, vec![1.0, 2.0, 3.0]).is_err());
    let a = m(2, 3, &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    assert_eq!((a.rows(), a.cols()), (2, 3));
    assert_eq!(a.get(1, 2), Some(6.0));
    assert_eq!(a.get(2, 0), None);
    assert_eq!(a.get(0, 3), None);
}

#[test]
fn multiplication() {
    let a = m(2, 2, &[1.0, 2.0, 3.0, 4.0]);
    let b = m(2, 2, &[5.0, 6.0, 7.0, 8.0]);
    assert_eq!(a.mul(&b).unwrap(), m(2, 2, &[19.0, 22.0, 43.0, 50.0]));
    let c = m(2, 3, &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    let d = m(3, 2, &[7.0, 8.0, 9.0, 10.0, 11.0, 12.0]);
    assert_eq!(c.mul(&d).unwrap(), m(2, 2, &[58.0, 64.0, 139.0, 154.0]));
    assert!(c.mul(&c).is_err());
}

#[test]
fn transposition() {
    let c = m(2, 3, &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    assert_eq!(c.transpose(), m(3, 2, &[1.0, 4.0, 2.0, 5.0, 3.0, 6.0]));
    assert_eq!(c.transpose().transpose(), c);
}

#[test]
fn determinants() {
    assert!(close(m(1, 1, &[5.0]).determinant().unwrap(), 5.0));
    assert!(close(m(2, 2, &[1.0, 2.0, 3.0, 4.0]).determinant().unwrap(), -2.0));
    assert!(close(m(3, 3, &[6.0, 1.0, 1.0, 4.0, -2.0, 5.0, 2.0, 8.0, 7.0]).determinant().unwrap(), -306.0));
    assert!(close(m(3, 3, &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0]).determinant().unwrap(), 0.0));
    let four = m(4, 4, &[1.0, 0.0, 2.0, -1.0, 3.0, 0.0, 0.0, 5.0, 2.0, 1.0, 4.0, -3.0, 1.0, 0.0, 5.0, 0.0]);
    assert!(close(four.determinant().unwrap(), 30.0));
    assert!(m(2, 3, &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]).determinant().is_err());
}
