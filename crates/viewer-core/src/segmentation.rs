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
                for (q, value) in f.iter_mut().enumerate().take(n) {
                    p[axis] = q;
                    *value = result[idx(p[0], p[1], p[2], d)];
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
                for (q, value) in out.iter_mut().enumerate().take(n) {
                    while splits[k + 1] < (q as f32) {
                        k += 1;
                    }
                    let delta = q as f32 - envelope[k] as f32;
                    *value = f[envelope[k]] + weight * delta * delta;
                }
                for (q, value) in out.iter().enumerate().take(n) {
                    p[axis] = q;
                    result[idx(p[0], p[1], p[2], d)] = *value;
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
    drop(values);
    let background: Vec<bool> = smooth.iter().map(|&v| v <= 45.).collect();
    let core: Vec<bool> = distance(&background, d, spacing)
        .into_iter()
        .map(|v| v > 25.)
        .collect();
    let core = largest_component(&core, d);
    drop(background);
    let mut mask: Vec<bool> = distance(&core, d, spacing)
        .into_iter()
        .zip(&smooth)
        .map(|(distance, &v)| distance <= 36. && v > 30.)
        .collect();
    drop(core);
    drop(smooth);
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
/// Approximate outer-head surface on the brain-mask working grid.
pub fn skin_surface(volume: &Volume, brain: &BrainMask) -> Vec<f32> {
    let d = brain.dims;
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
    let smooth = gaussian(&values, d, [0.8; 3]);
    drop(values);
    let head: Vec<bool> = smooth.iter().map(|&v| v > 22.).collect();
    drop(smooth);
    let mut head = largest_component(&closing(&head, d, spacing, 4.), d);
    fill_sagittal_holes(&mut head, d);
    let as_float = |v: &[bool]| {
        v.iter()
            .map(|&b| if b { 1. } else { 0. })
            .collect::<Vec<_>>()
    };
    gaussian(&as_float(&head), d, [0.65; 3])
}

/// Experimental intensity-derived skull, adapted from Dogdas et al. (2005).
/// Native MRI sampling is retained. This is not the illustrative distance shell.
/// https://pmc.ncbi.nlm.nih.gov/articles/PMC6871678/
pub struct SkullSegmentation {
    pub values: Vec<bool>,
    pub skull_threshold: f32,
}

fn dilate_mm(mask: &[bool], d: [usize; 3], spacing: [f32; 3], r: f32) -> Vec<bool> {
    distance(mask, d, spacing)
        .into_iter()
        .map(|v| v <= r * r)
        .collect()
}
fn erode_mm(mask: &[bool], d: [usize; 3], spacing: [f32; 3], r: f32) -> Vec<bool> {
    let inverse: Vec<_> = mask.iter().map(|&v| !v).collect();
    distance(&inverse, d, spacing)
        .into_iter()
        .map(|v| v > r * r)
        .collect()
}

/// Separable box morphology with zero-valued exterior; linear in voxel count.
fn box_morphology(mask: &[bool], d: [usize; 3], radius: [usize; 3], dilation: bool) -> Vec<bool> {
    let mut result = mask.to_vec();
    let mut output = vec![false; mask.len()];
    for axis in 0..3 {
        let other: Vec<_> = (0..3).filter(|&i| i != axis).collect();
        let n = d[axis];
        let r = radius[axis];
        let mut prefix = vec![0usize; n + 1];
        for b in 0..d[other[1]] {
            for a in 0..d[other[0]] {
                let mut p = [0; 3];
                p[other[0]] = a;
                p[other[1]] = b;
                prefix[0] = 0;
                for q in 0..n {
                    p[axis] = q;
                    prefix[q + 1] = prefix[q] + usize::from(result[idx(p[0], p[1], p[2], d)]);
                }
                for q in 0..n {
                    let lo = q.saturating_sub(r);
                    let hi = (q + r + 1).min(n);
                    let count = prefix[hi] - prefix[lo];
                    p[axis] = q;
                    output[idx(p[0], p[1], p[2], d)] = if dilation {
                        count > 0
                    } else {
                        count == 2 * r + 1
                    };
                }
            }
        }
        std::mem::swap(&mut result, &mut output);
    }
    result
}

pub fn segment_skull(volume: &Volume, brain: &BrainMask) -> SkullSegmentation {
    let d = volume.dims;
    let spacing = volume.spacing;
    // Explicit adaptation: Gaussian denoising instead of Python/ITK curvature diffusion,
    // and the runtime Rust brain prior instead of the offline atlas-based ITK mask.
    let smooth = gaussian(&volume.values, d, [0.65, 0.65, 0.65 / spacing[2]]);
    let mut native_brain = vec![false; volume.values.len()];
    let mut sum = 0f64;
    let mut count = 0usize;
    for z in 0..d[2] {
        for y in 0..d[1] {
            for x in 0..d[0] {
                let i = idx(x, y, z, d);
                native_brain[i] = brain.contains(x, y, z);
                if !native_brain[i] && volume.values[i] > 0. {
                    sum += volume.values[i] as f64;
                    count += 1;
                }
            }
        }
    }
    let threshold = (sum / count.max(1) as f64) as f32;
    // The empirical scalp threshold rejected scalp in the Python experiment;
    // retain its explicit scan-specific correction (22 intensity units).
    let scalp: Vec<_> = smooth.iter().map(|&v| v > 22.).collect();
    let mut head = dilate_mm(&scalp, d, spacing, 2.);
    drop(scalp);
    fill_sagittal_holes(&mut head, d);
    head = largest_component(&erode_mm(&head, d, spacing, 2.), d);
    fill_sagittal_holes(&mut head, d);
    let radius = [12, 12, (12. / spacing[2]).round() as usize];
    let opened = box_morphology(&box_morphology(&head, d, radius, false), d, radius, true);
    drop(head);
    let modified = erode_mm(&opened, d, spacing, 2.);
    drop(opened);
    let brain2 = dilate_mm(&native_brain, d, spacing, 2.);
    let brain1 = dilate_mm(&native_brain, d, spacing, 1.);
    drop(native_brain);
    let initial: Vec<_> = smooth
        .iter()
        .enumerate()
        .map(|(i, &v)| (v <= threshold || brain2[i]) && modified[i])
        .collect();
    drop(brain2);
    let mut outer = closing(&largest_component(&initial, d), d, spacing, 4.);
    drop(initial);
    fill_sagittal_holes(&mut outer, d);
    for i in 0..outer.len() {
        outer[i] = (outer[i] && modified[i]) || brain1[i];
    }
    drop(modified);
    let eroded_outer = erode_mm(&outer, d, spacing, 1.);
    let bright: Vec<_> = smooth
        .iter()
        .enumerate()
        .map(|(i, &v)| (v > threshold && eroded_outer[i]) || brain1[i])
        .collect();
    drop(smooth);
    drop(eroded_outer);
    let inner = dilate_mm(&erode_mm(&bright, d, spacing, 4.), d, spacing, 4.);
    drop(bright);
    let minimum_interior = erode_mm(&outer, d, spacing, 4.);
    let values = outer
        .iter()
        .enumerate()
        .map(|(i, &v)| v && !(inner[i] || minimum_interior[i] || brain1[i]))
        .collect();
    SkullSegmentation {
        values,
        skull_threshold: threshold,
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
    fn skull_follows_a_synthetic_low_signal_bone_band() {
        use glam::Vec3;
        let dims = [64, 64, 64];
        let md = [32, 32, 64];
        let mut volume = Volume {
            dims,
            spacing: [1.; 3],
            origin: Vec3::ZERO,
            column_direction: Vec3::X,
            row_direction: Vec3::Y,
            normal: Vec3::Z,
            values: vec![0.; 64 * 64 * 64],
        };
        let mut prior = BrainMask {
            dims: md,
            values: vec![false; 32 * 32 * 64],
        };
        for z in 0..64 {
            for y in 0..64 {
                for x in 0..64 {
                    let r = Vec3::new(x as f32 - 32., y as f32 - 32., z as f32 - 32.).length();
                    volume.values[idx(x, y, z, dims)] = if r < 20. {
                        80.
                    } else if r < 23. {
                        2.
                    } else if r < 29. {
                        100.
                    } else {
                        0.
                    };
                    if x % 2 == 0 && y % 2 == 0 {
                        prior.values[idx(x / 2, y / 2, z, md)] = r < 12.;
                    }
                }
            }
        }
        let result = segment_skull(&volume, &prior);
        let mut recovered = 0;
        let mut target = 0;
        for z in 0..64 {
            for y in 0..64 {
                for x in 0..64 {
                    let i = idx(x, y, z, dims);
                    let r = Vec3::new(x as f32 - 32., y as f32 - 32., z as f32 - 32.).length();
                    if (20.5..22.5).contains(&r) {
                        target += 1;
                        recovered += usize::from(result.values[i]);
                    }
                    if r < 13. || r > 28. {
                        assert!(!result.values[i]);
                    }
                }
            }
        }
        assert!(
            recovered as f32 / target as f32 > 0.5,
            "Failed to recover dark skull band: {recovered}/{target}"
        );
        assert!(result.skull_threshold > 2. && result.skull_threshold < 80.);
    }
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
