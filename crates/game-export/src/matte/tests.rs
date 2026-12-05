use super::*;

/// The area of the triangles, and whether every one turns counter-clockwise on screen, lies
/// in the region and has no edge longer than [`MATTE_EDGE`].
fn sound(points: &[[f32; 2]], triangles: &[[u32; 3]], width: u32, height: u32) -> f32 {
    let mut area = 0.0;
    for triangle in triangles {
        let [a, b, c] = triangle.map(|at| points[at as usize]);
        let turn = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        assert!(turn < 0.0, "{triangle:?} turns clockwise or is flat");
        for (p, q) in [(a, b), (b, c), (c, a)] {
            let length = (p[0] - q[0]).hypot(p[1] - q[1]);
            assert!(length <= MATTE_EDGE + 1e-3, "an edge of {length}");
        }
        area -= turn / 2.0;
    }
    assert!(points.iter().all(|&[x, y]| (0.0..=width as f32).contains(&x) && (0.0..=height as f32).contains(&y)));
    area
}

/// Whether `at` is in one of the triangles.
fn covered(points: &[[f32; 2]], triangles: &[[u32; 3]], at: [f32; 2]) -> bool {
    triangles.iter().any(|triangle| {
        let [a, b, c] = triangle.map(|at| points[at as usize]);
        let side = |p: [f32; 2], q: [f32; 2]| (q[0] - p[0]) * (at[1] - p[1]) - (q[1] - p[1]) * (at[0] - p[0]);
        side(a, b) <= 0.0 && side(b, c) <= 0.0 && side(c, a) <= 0.0
    })
}

fn mask_of(width: u32, height: u32, matte: impl Fn(f32, f32) -> bool) -> Vec<bool> {
    (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).map(|(x, y)| matte(x as f32 + 0.5, y as f32 + 0.5)).collect()
}

/// A ring: its triangles cover the matte pixels and leave the hole and the outside, but
/// within a pixel of the outlines, which simplifying moves; its area is the pixels'.
#[test]
fn a_ring_is_traced_with_its_hole() {
    let (width, height) = (70, 50);
    let radius = |x: f32, y: f32| (x - 35.0).hypot(y - 25.0);
    let mask = mask_of(width, height, |x, y| (6.0..=22.0).contains(&radius(x, y)));
    let (points, triangles) = shape(&mask, width, height);
    let area = sound(&points, &triangles, width, height);
    let pixels = mask.iter().filter(|matte| **matte).count() as f32;
    assert!((area - pixels).abs() < pixels * 0.03, "{area} for {pixels} pixels");
    for y in 0..height {
        for x in 0..width {
            let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
            let r = radius(cx, cy);
            if (r - 6.0).abs() > 1.5 && (r - 22.0).abs() > 1.5 {
                assert_eq!(covered(&points, &triangles, [cx, cy]), mask[(y * width + x) as usize], "at {x}, {y}");
            }
        }
    }
}

/// Two pixels that touch only by their corners: each is covered, the two others are not.
#[test]
fn pixels_touching_by_a_corner_are_both_covered() {
    let mask = vec![true, false, false, true];
    let (points, triangles) = shape(&mask, 2, 2);
    let area = sound(&points, &triangles, 2, 2);
    assert!((area - 2.0).abs() < 1e-4, "{area}");
    for (at, matte) in [([0.5, 0.5], true), ([1.5, 1.5], true), ([1.5, 0.5], false), ([0.5, 1.5], false)] {
        assert_eq!(covered(&points, &triangles, at), matte, "{at:?}");
    }
}

/// A long thin bar and a large block are cut into triangles no longer than [`MATTE_EDGE`],
/// inside too, so that a bend bends the shape.
#[test]
fn long_edges_are_split() {
    for (width, height) in [(200, 3), (100, 80)] {
        let mask = vec![true; (width * height) as usize];
        let (points, triangles) = shape(&mask, width, height);
        let area = sound(&points, &triangles, width, height);
        let whole = (width * height) as f32;
        assert!((area - whole).abs() < whole * 1e-5, "{area}");
    }
}

#[test]
fn a_region_with_nothing_matte_has_no_triangles() {
    assert_eq!(shape(&[false; 12], 4, 3), (Vec::new(), Vec::new()));
    // Nor one less than half opaque, read from a page.
    let mut page = Picture::new(4, 3);
    page.pixels.iter_mut().for_each(|pixel| *pixel = [255, 255, 255, MATTE_ALPHA - 1]);
    let region = Region { page: 0, x: 0, y: 0, width: 4, height: 3, rotated: false };
    assert!(mask(&page, &region).iter().all(|matte| !matte));
}

/// A region turned onto its page is read as the drawing stands.
#[test]
fn a_turned_region_is_read_as_the_drawing_stands() {
    // The drawing 3 wide and 2 high, matte at its top left and bottom right; turned a
    // quarter clockwise, its top row is the spot's right column.
    let drawing = [[true, false, false], [false, false, true]];
    let mut page = Picture::new(10, 10);
    let (sx, sy) = (4, 5);
    for (y, row) in drawing.iter().enumerate() {
        for (x, matte) in row.iter().enumerate() {
            let (px, py) = (sx + 2 - 1 - y as u32, sy + x as u32);
            page.pixels[(py * page.width + px) as usize] = [0, 0, 0, if *matte { 255 } else { 0 }];
        }
    }
    let region = Region { page: 0, x: sx, y: sy, width: 3, height: 2, rotated: true };
    assert_eq!(mask(&page, &region), drawing.concat());
}

/// Large shapes, which the lattice fills, keep every edge short however the outline meets
/// it: halving long edges in the Delaunay triangulation of the lattice made new ones without
/// end (HUHU's body, 2026-12-05; the lobed shapes of 29 and 39 did so too).
#[test]
fn large_shapes_have_no_long_edge() {
    for k in [0, 29, 39] {
        let (width, height) = (500 + k * 13, 400 + k * 7);
        let (cx, cy) = (width as f32 / 2.0 + k as f32 * 0.37, height as f32 / 2.0 - k as f32 * 0.21);
        let lobes = 3.0 * (1.0 + k as f32 * 0.05);
        let mask = mask_of(width, height, |x, y| {
            let (dx, dy) = (x - cx, y - cy);
            dx.hypot(dy) <= height as f32 * 0.4 * (1.0 + 0.15 * (dy.atan2(dx) * lobes).sin())
        });
        let (points, triangles) = shape(&mask, width, height);
        let area = sound(&points, &triangles, width, height);
        let pixels = mask.iter().filter(|matte| **matte).count() as f32;
        assert!((area - pixels).abs() < pixels * 0.01, "{area} for {pixels} pixels");
    }
}
