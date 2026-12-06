//! Deterministic, atlas-free brain extraction performed on the receiving machine.
//! This is an approximate intensity/morphology mask, not ITKSkullStrip.
use crate::volume::Volume;
use std::collections::VecDeque;

pub struct BrainMask {
    pub dims: [usize; 3],
    pub values: Vec<bool>,
}
fn idx(x: usize, y: usize, z: usize, d: [usize; 3]) -> usize {
    x + d[0] * (y + d[1] * z)
}

fn gaussian(values: &[f32], d: [usize; 3], sigma: [f32; 3]) -> Vec<f32> {
    let mut a = values.to_vec();
    let mut b = vec![0.; a.len()];
    for axis in 0..3 {
        let radius = (sigma[axis] * 3.).ceil() as isize;
        let mut kernel: Vec<f32> = (-radius..=radius)
            .map(|v| (-0.5 * (v as f32 / sigma[axis]).powi(2)).exp())
            .collect();
        let sum: f32 = kernel.iter().sum();
        for v in &mut kernel {
            *v /= sum;
        }
        for z in 0..d[2] {
            for y in 0..d[1] {
                for x in 0..d[0] {
                    let point = [x, y, z];
                    let mut value = 0.;
                    for (k, &weight) in kernel.iter().enumerate() {
                        let mut p = point;
                        p[axis] = (point[axis] as isize + k as isize - radius)
                            .clamp(0, d[axis] as isize - 1)
                            as usize;
                        value += a[idx(p[0], p[1], p[2], d)] * weight;
                    }
                    b[idx(x, y, z, d)] = value;
                }
            }
        }
        std::mem::swap(&mut a, &mut b);
    }
    a
}

/// Squared Euclidean distance to true voxels, with physical axis spacing.
fn distance(target: &[bool], d: [usize; 3], spacing: [f32; 3]) -> Vec<f32> {
    let mut result: Vec<f32> = target.iter().map(|&v| if v { 0. } else { 1e12 }).collect();
    let max = *d.iter().max().unwrap();
    let mut f = vec![0.; max];
    let mut out = vec![0.; max];
    let mut envelope = vec![0usize; max];
    let mut splits = vec![0.; max + 1];
    for axis in 0..3 {
        let other: Vec<_> = (0..3).filter(|&a| a != axis).collect();
        let n = d[axis];
        let weight = spacing[axis] * spacing[axis];
        for b in 0..d[other[1]] {
            for a in 0..d[other[0]] {
                let mut p = [0; 3];
                p[other[0]] = a;
                p[other[1]] = b;
                for q in 0..n {
                    p[axis] = q;
                    f[q] = result[idx(p[0], p[1], p[2], d)];
                }
                let mut k = 0;
                envelope[0] = 0;
                splits[0] = f32::NEG_INFINITY;
                splits[1] = f32::INFINITY;
                for q in 1..n {
                    let mut v = envelope[k];
                    let mut s = ((f[q] + weight * (q * q) as f32)
                        - (f[v] + weight * (v * v) as f32))
                        / (2. * weight * (q - v) as f32);
                    while k > 0 && s <= splits[k] {
                        k -= 1;
                        v = envelope[k];
                        s = ((f[q] + weight * (q * q) as f32) - (f[v] + weight * (v * v) as f32))
                            / (2. * weight * (q - v) as f32);
                    }
                    k += 1;
                    envelope[k] = q;
                    splits[k] = s;
                    splits[k + 1] = f32::INFINITY;
                }
                k = 0;
                for q in 0..n {
                    while splits[k + 1] < (q as f32) {
                        k += 1;
                    }
                    let delta = q as f32 - envelope[k] as f32;
                    out[q] = f[envelope[k]] + weight * delta * delta;
                }
                for q in 0..n {
                    p[axis] = q;
                    result[idx(p[0], p[1], p[2], d)] = out[q];
                }
            }
        }
    }
    result
}
fn largest_component(mask: &[bool], d: [usize; 3]) -> Vec<bool> {
    let mut seen = vec![false; mask.len()];
    let mut largest = Vec::new();
    let mut queue = VecDeque::new();
    for seed in 0..mask.len() {
        if !mask[seed] || seen[seed] {
            continue;
        }
        let mut component = Vec::new();
        seen[seed] = true;
        queue.push_back(seed);
        while let Some(i) = queue.pop_front() {
            component.push(i);
            let x = i % d[0];
            let y = (i / d[0]) % d[1];
            let z = i / (d[0] * d[1]);
            for neighbor in [
                if x > 0 { Some(i - 1) } else { None },
                if x + 1 < d[0] { Some(i + 1) } else { None },
                if y > 0 { Some(i - d[0]) } else { None },
                if y + 1 < d[1] { Some(i + d[0]) } else { None },
                if z > 0 { Some(i - d[0] * d[1]) } else { None },
                if z + 1 < d[2] {
                    Some(i + d[0] * d[1])
                } else {
                    None
                },
            ]
            .into_iter()
            .flatten()
            {
                if mask[neighbor] && !seen[neighbor] {
                    seen[neighbor] = true;
                    queue.push_back(neighbor);
                }
            }
        }
        if component.len() > largest.len() {
            largest = component;
        }
    }
    let mut result = vec![false; mask.len()];
    for i in largest {
        result[i] = true;
    }
    result
}
fn closing(mask: &[bool], d: [usize; 3], spacing: [f32; 3], radius: f32) -> Vec<bool> {
    let dilated: Vec<bool> = distance(mask, d, spacing)
        .into_iter()
        .map(|v| v <= radius * radius)
        .collect();
    let inverse: Vec<bool> = dilated.iter().map(|&v| !v).collect();
    distance(&inverse, d, spacing)
        .into_iter()
        .map(|v| v > radius * radius)
        .collect()
}
fn fill_sagittal_holes(mask: &mut [bool], d: [usize; 3]) {
    let plane = d[0] * d[1];
    let mut queue = VecDeque::new();
    let mut visited = vec![false; plane];
    for z in 0..d[2] {
        visited.fill(false);
        let offset = z * plane;
        for y in 0..d[1] {
            for x in 0..d[0] {
                if (x == 0 || y == 0 || x + 1 == d[0] || y + 1 == d[1])
                    && !mask[offset + x + y * d[0]]
                {
                    let i = x + y * d[0];
                    visited[i] = true;
                    queue.push_back(i);
                }
            }
        }
        while let Some(i) = queue.pop_front() {
            let x = i % d[0];
            let y = i / d[0];
            for next in [
                if x > 0 { Some(i - 1) } else { None },
                if x + 1 < d[0] { Some(i + 1) } else { None },
                if y > 0 { Some(i - d[0]) } else { None },
                if y + 1 < d[1] { Some(i + d[0]) } else { None },
            ]
            .into_iter()
            .flatten()
            {
                if !visited[next] && !mask[offset + next] {
                    visited[next] = true;
                    queue.push_back(next);
                }
            }
        }
        for i in 0..plane {
            if !visited[i] {
                mask[offset + i] = true;
            }
        }
    }
}
pub fn extract(volume: &Volume) -> BrainMask {
    let [nx, ny, nz] = volume.dims;
    let d = [nx.div_ceil(2), ny.div_ceil(2), nz];
    let spacing = [
        volume.spacing[0] * 2.,
        volume.spacing[1] * 2.,
        volume.spacing[2],
    ];
    let mut values = vec![0.; d.iter().product()];
    for z in 0..d[2] {
        for y in 0..d[1] {
            for x in 0..d[0] {
                values[idx(x, y, z, d)] = volume.values[idx(x * 2, y * 2, z, volume.dims)];
            }
        }
    }
    let smooth = gaussian(&values, d, [0.65; 3]);
    let background: Vec<bool> = smooth.iter().map(|&v| v <= 45.).collect();
    let core: Vec<bool> = distance(&background, d, spacing)
        .into_iter()
        .map(|v| v > 25.)
        .collect();
    let core = largest_component(&core, d);
    let mut mask: Vec<bool> = distance(&core, d, spacing)
        .into_iter()
        .zip(&smooth)
        .map(|(distance, &v)| distance <= 36. && v > 30.)
        .collect();
    mask = closing(&mask, d, spacing, 4.);
    fill_sagittal_holes(&mut mask, d);
    mask = closing(&mask, d, spacing, 6.);
    let f: Vec<f32> = mask.iter().map(|&v| if v { 1. } else { 0. }).collect();
    mask = gaussian(&f, d, [1., 1., 2.])
        .into_iter()
        .map(|v| v > 0.35)
        .collect();
    fill_sagittal_holes(&mut mask, d);
    BrainMask {
        dims: d,
        values: mask,
    }
}
impl BrainMask {
    pub fn contains(&self, x: usize, y: usize, z: usize) -> bool {
        self.values[idx(
            (x / 2).min(self.dims[0] - 1),
            (y / 2).min(self.dims[1] - 1),
            z,
            self.dims,
        )]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distances_use_physical_spacing() {
        let d = [5, 5, 5];
        let mut mask = vec![false; 125];
        mask[idx(2, 2, 2, d)] = true;
        let dist = distance(&mask, d, [1., 2., 3.]);
        assert_eq!(dist[idx(3, 2, 2, d)], 1.);
        assert_eq!(dist[idx(2, 3, 2, d)], 4.);
        assert_eq!(dist[idx(2, 2, 3, d)], 9.);
        assert_eq!(dist[idx(3, 3, 3, d)], 14.);
    }
}
