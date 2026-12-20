//! Minimum-error boundary cuts through the overlap strips of a quilting block.
//!
//! Each strip that overlaps placed pixels gets a cheapest 8-connected path along it, found by
//! dynamic programming over the squared difference of old and new pixels. On the side of the
//! path facing the neighbour the old pixels stay; everything else takes the new block.

use crate::image::Image;

/// Which side of a strip's path keeps the old pixels.
#[derive(Clone, Copy)]
enum Keep {
    /// Pixels before the path (left of a vertical one, above a horizontal one).
    Before,
    /// Pixels after the path.
    After,
}

/// One overlap strip of the block.
#[derive(Clone, Copy)]
struct Strip {
    /// `true` for a strip running top to bottom (left or right edge).
    vertical: bool,
    /// First column (vertical) or row (horizontal) of the strip, in block coordinates.
    start: usize,
    /// Which side keeps the old pixels.
    keep: Keep,
}

/// For each pixel of the `b × b` block (row-major), whether the new block replaces the old.
///
/// `filled` marks old pixels that exist; unfilled pixels always take the new block.
pub(super) fn take_new(
    old: &Image,
    new: &Image,
    filled: &[bool],
    overlap: usize,
    step: usize,
) -> Vec<bool> {
    let b = old.width();
    let strips = [
        Strip {
            vertical: true,
            start: 0,
            keep: Keep::Before,
        },
        Strip {
            vertical: true,
            start: step,
            keep: Keep::After,
        },
        Strip {
            vertical: false,
            start: 0,
            keep: Keep::Before,
        },
        Strip {
            vertical: false,
            start: step,
            keep: Keep::After,
        },
    ];

    let mut keep_old = vec![false; b * b];
    for strip in strips {
        mark_kept(&mut keep_old, old, new, filled, overlap, strip);
    }

    (0..b * b).map(|k| !filled[k] || !keep_old[k]).collect()
}

/// Cut `strip` and mark the pixels on its kept side; strips over nothing placed are skipped.
fn mark_kept(
    keep_old: &mut [bool],
    old: &Image,
    new: &Image,
    filled: &[bool],
    overlap: usize,
    strip: Strip,
) {
    let b = old.width();
    // Strip-local (along, across) to block index.
    let index = |along: usize, across: usize| {
        let a = strip.start + across;
        if strip.vertical {
            along * b + a
        } else {
            a * b + along
        }
    };

    let error: Vec<f32> = (0..b * overlap)
        .map(|k| {
            let idx = index(k / overlap, k % overlap);
            if !filled[idx] {
                return 0.0;
            }

            let (o, n) = (old.pixels()[idx], new.pixels()[idx]);
            (0..3).map(|c| (o[c] - n[c]).powi(2)).sum()
        })
        .collect();
    if !(0..b * overlap).any(|k| filled[index(k / overlap, k % overlap)]) {
        return;
    }

    let path = cheapest_path(&error, overlap, b);
    for (along, &cut) in path.iter().enumerate() {
        for across in 0..overlap {
            let kept = match strip.keep {
                Keep::Before => across < cut,
                Keep::After => across > cut,
            };
            keep_old[index(along, across)] |= kept;
        }
    }
}

/// The cheapest 8-connected path down an `width × length` error grid (row-major, `width`
/// columns): one column index per row.
fn cheapest_path(error: &[f32], width: usize, length: usize) -> Vec<usize> {
    let mut cost = error.to_vec();
    for row in 1..length {
        for col in 0..width {
            let best = predecessors(col, width)
                .map(|c| cost[(row - 1) * width + c])
                .fold(f32::INFINITY, f32::min);
            cost[row * width + col] += best;
        }
    }

    backtrack(&cost, width, length)
}

/// Columns `col - 1..=col + 1` clipped to `0..width`.
fn predecessors(col: usize, width: usize) -> std::ops::RangeInclusive<usize> {
    col.saturating_sub(1)..=(col + 1).min(width - 1)
}

/// Walk accumulated `cost` from the cheapest bottom cell back up to the top.
fn backtrack(cost: &[f32], width: usize, length: usize) -> Vec<usize> {
    let argmin = |row: usize, cols: std::ops::RangeInclusive<usize>| {
        cols.min_by(|&a, &b| cost[row * width + a].total_cmp(&cost[row * width + b]))
            .expect("non-empty column range")
    };

    let mut path = vec![0; length];
    path[length - 1] = argmin(length - 1, 0..=width - 1);
    for row in (0..length - 1).rev() {
        path[row] = argmin(row, predecessors(path[row + 1], width));
    }

    path
}

#[cfg(test)]
mod tests {
    //! The path follows the cheap column.

    use super::*;

    /// A zero-cost column attracts the path everywhere.
    #[test]
    fn path_follows_valley() {
        let (width, length) = (5, 8);
        let error: Vec<f32> = (0..width * length)
            .map(|k| if k % width == 3 { 0.0 } else { 1.0 })
            .collect();
        assert_eq!(cheapest_path(&error, width, length), vec![3; length]);
    }
}
