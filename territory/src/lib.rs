//! The pixel canvas's territories: every run of touching pixels of one colour, found across the
//! whole canvas at once, and who painted the most of the biggest ones.
//!
//! `bench/territory.php` is the same code in PHP, line for line, so both find the same regions in
//! the same order and their hashes match. The comparison on /canvas is measured with the two.

/// How the canvas splits into territories.
pub struct Territories {
    /// Each pixel's region, numbered from 1 in the order their first pixels come, row by row.
    /// Pixels nobody painted, and the background colour 0, are in no region: 0.
    pub labels: Vec<u32>,
    /// How many regions there are.
    pub regions: u32,
    /// The biggest regions, biggest first.
    pub top: Vec<Territory>,
}

/// One region of touching pixels of one colour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Territory {
    pub label: u32,
    pub color: u8,
    pub size: u32,
    /// Its first pixel, row by row, as an index into the canvas.
    pub first: u32,
    /// Who painted the most of it.
    pub owner: u32,
}

/// Finds every region of `width`-wide `pixels`, where a region is painted pixels of one colour that
/// touch up, down, left or right, and ranks the `count` biggest. `owners` says who painted each
/// pixel, 0 for nobody: the logo and the background belong to no region.
pub fn territories(pixels: &[u8], owners: &[u32], width: usize, count: usize) -> Territories {
    let n = pixels.len();
    let mut labels = vec![0u32; n];
    // Each provisional label's parent: a label is its own parent until it's joined to a smaller one.
    let mut parent: Vec<u32> = vec![0];

    // First pass: a pixel takes the label of the pixel to its left or above it when they're the
    // same colour, and when both are, their labels are one region...
    for i in 0..n {
        let color = pixels[i];
        if color == 0 || owners[i] == 0 {
            continue;
        }
        let x = i % width;
        let left = if x > 0 && pixels[i - 1] == color { labels[i - 1] } else { 0 };
        let up = if i >= width && pixels[i - width] == color { labels[i - width] } else { 0 };
        if left == 0 && up == 0 {
            let label = parent.len() as u32;
            parent.push(label);
            labels[i] = label;
        } else if up == 0 {
            labels[i] = left;
        } else if left == 0 {
            labels[i] = up;
        } else {
            labels[i] = left;
            if left != up {
                let (a, b) = (find(&mut parent, left), find(&mut parent, up));
                if a < b {
                    parent[b as usize] = a;
                } else if b < a {
                    parent[a as usize] = b;
                }
            }
        }
    }

    // Number the regions in the order their first labels came. A root is the smallest label in
    // its region, so it's numbered before the rest of it...
    let mut numbers = vec![0u32; parent.len()];
    let mut regions = 0;
    for label in 1..parent.len() {
        let root = find(&mut parent, label as u32) as usize;
        if root == label {
            regions += 1;
            numbers[label] = regions;
        } else {
            numbers[label] = numbers[root];
        }
    }

    // Second pass: each pixel's final region, and each region's colour, size and first pixel...
    let regions_len = regions as usize + 1;
    let mut sizes = vec![0u32; regions_len];
    let mut firsts = vec![0u32; regions_len];
    let mut colors = vec![0u8; regions_len];
    for i in 0..n {
        let label = numbers[labels[i] as usize];
        labels[i] = label;
        if label == 0 {
            continue;
        }
        let region = label as usize;
        if sizes[region] == 0 {
            firsts[region] = i as u32;
            colors[region] = pixels[i];
        }
        sizes[region] += 1;
    }

    // The biggest regions, the earlier first when two are the same size...
    let mut best: Vec<u32> = Vec::with_capacity(count + 1);
    for region in 1..regions_len {
        let size = sizes[region];
        let mut at = best.len();
        while at > 0 && sizes[best[at - 1] as usize] < size {
            at -= 1;
        }
        if at < count {
            best.insert(at, region as u32);
            best.truncate(count);
        }
    }

    // Third pass: who painted the most of each of those, the earlier painter when two tie...
    let mut slots = vec![0u8; regions_len];
    for (slot, &region) in best.iter().enumerate() {
        slots[region as usize] = slot as u8 + 1;
    }
    let mut tallies: Vec<std::collections::HashMap<u32, u32>> = vec![Default::default(); best.len()];
    for i in 0..n {
        let slot = slots[labels[i] as usize];
        if slot != 0 {
            *tallies[slot as usize - 1].entry(owners[i]).or_insert(0) += 1;
        }
    }

    let top = best
        .iter()
        .zip(&tallies)
        .map(|(&region, tally)| {
            let mut owner = (0, 0);
            for (&who, &pixels) in tally {
                if pixels > owner.1 || (pixels == owner.1 && who < owner.0) {
                    owner = (who, pixels);
                }
            }
            let region = region as usize;
            Territory { label: region as u32, color: colors[region], size: sizes[region], first: firsts[region], owner: owner.0 }
        })
        .collect();

    Territories { labels, regions, top }
}

/// The root of a label's region, halving the path to it on the way.
fn find(parent: &mut [u32], mut label: u32) -> u32 {
    while parent[label as usize] != label {
        parent[label as usize] = parent[parent[label as usize] as usize];
        label = parent[label as usize];
    }
    label
}

/// A checksum of every pixel's region, which the PHP port computes the same way.
pub fn hash(labels: &[u32]) -> u64 {
    labels.iter().fold(0u64, |hash, &label| (hash * 31 + u64::from(label)) % 1_000_000_007)
}

/// A canvas painted by `painters` people with `strokes` square strokes of every colour, black
/// included, as the comparison paints it. The same seed paints the same canvas in PHP.
pub fn sample(width: usize, strokes: u32, painters: u32, mut seed: u32) -> (Vec<u8>, Vec<u32>) {
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    let mut pixels = vec![0u8; width * width];
    let mut owners = vec![0u32; width * width];
    for _ in 0..strokes {
        let x = next() as usize % width;
        let y = next() as usize % width;
        let brush = 1 + next() as usize % 16;
        let color = (next() % 16) as u8;
        let owner = 1 + next() % painters;
        for row in y..(y + brush).min(width) {
            for col in x..(x + brush).min(width) {
                pixels[row * width + col] = color;
                owners[row * width + col] = owner;
            }
        }
    }
    (pixels, owners)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads a picture drawn in digits, one row a line.
    fn picture(rows: &[&str]) -> (Vec<u8>, usize) {
        let pixels = rows.iter().flat_map(|row| row.bytes().map(|b| b - b'0')).collect();
        (pixels, rows[0].len())
    }

    #[test]
    fn a_u_shape_is_one_region_though_its_arms_start_apart() {
        let (pixels, width) = picture(&["1001", "1001", "1111"]);
        let found = territories(&pixels, &vec![1; pixels.len()], width, 10);
        assert_eq!(found.regions, 1);
        assert_eq!(found.top, vec![Territory { label: 1, color: 1, size: 8, first: 0, owner: 1 }]);
    }

    #[test]
    fn diagonal_pixels_and_other_colours_dont_join() {
        let (pixels, width) = picture(&["12", "21"]);
        let found = territories(&pixels, &vec![1; pixels.len()], width, 10);
        assert_eq!(found.regions, 4);
        assert_eq!(found.labels, vec![1, 2, 3, 4]);
    }

    #[test]
    fn a_staircase_joins_through_several_merges() {
        // Every column starts its own label, and the bottom row joins them all...
        let (pixels, width) = picture(&["30303", "30303", "33333"]);
        let found = territories(&pixels, &vec![2; pixels.len()], width, 10);
        assert_eq!(found.regions, 1);
        assert!(found.labels.iter().zip(&pixels).all(|(&label, &color)| label == u32::from(color != 0)));
    }

    #[test]
    fn the_logo_belongs_to_nobody_and_joins_nothing() {
        // Two painted blobs of the logo's red, either side of it...
        let (pixels, width) = picture(&["888", "888"]);
        let owners = vec![3, 0, 4, 3, 0, 4];
        let found = territories(&pixels, &owners, width, 10);
        assert_eq!(found.regions, 2);
        assert_eq!(found.labels, vec![1, 0, 2, 1, 0, 2]);
        assert_eq!(found.top.iter().map(|t| (t.size, t.owner)).collect::<Vec<_>>(), vec![(2, 3), (2, 4)]);
    }

    #[test]
    fn the_biggest_come_first_and_belong_to_whoever_painted_most_of_them() {
        let (pixels, width) = picture(&["1102", "1102", "0002"]);
        let owners = vec![7, 7, 0, 5, 9, 7, 0, 5, 0, 0, 0, 0];
        let found = territories(&pixels, &owners, width, 1);
        assert_eq!(found.top, vec![Territory { label: 1, color: 1, size: 4, first: 0, owner: 7 }]);

        let found = territories(&pixels, &owners, width, 5);
        // Its last pixel is the logo's, which nobody painted...
        assert_eq!(found.top[1], Territory { label: 2, color: 2, size: 2, first: 3, owner: 5 });
    }
}
