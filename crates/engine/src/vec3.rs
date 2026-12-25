//! Points and directions as three numbers.

pub type V = [f64; 3];

#[inline(always)]
pub fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
#[inline(always)]
pub fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
#[inline(always)]
pub fn mul(a: V, f: f64) -> V {
    [a[0] * f, a[1] * f, a[2] * f]
}
#[inline(always)]
pub fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
#[inline(always)]
pub fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
#[inline(always)]
pub fn len(a: V) -> f64 {
    dot(a, a).sqrt()
}
#[inline(always)]
pub fn unit(a: V) -> V {
    let l = len(a);
    if l > 0.0 { mul(a, 1.0 / l) } else { a }
}
/// Any direction at a right angle to a unit vector.
pub fn beside(a: V) -> V {
    let b = if a[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    unit(cross(a, b))
}
