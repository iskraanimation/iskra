use super::*;

/// A picture of one colour, its own number in red, so where it went can be told.
fn solid(width: u32, height: u32, red: u8) -> Picture {
    Picture { width, height, pixels: vec![[red, 0, 0, 255]; width as usize * height as usize] }
}

/// The box each picture takes on its page, turned where it is.
fn boxes(pictures: &[Picture], spots: &[Spot]) -> Vec<(u32, [u32; 4])> {
    pictures
        .iter()
        .zip(spots)
        .map(|(picture, spot)| {
            let (w, h) = if spot.rotated { (picture.height, picture.width) } else { (picture.width, picture.height) };
            (spot.page, [spot.x, spot.y, w, h])
        })
        .collect()
}

/// No two boxes on a page nearer than the padding, and each on its page.
fn apart(pages: &[Picture], boxes: &[(u32, [u32; 4])], padding: [u32; 2]) {
    for (index, (page, [x, y, w, h])) in boxes.iter().enumerate() {
        let sheet = &pages[*page as usize];
        assert!(x + w <= sheet.width && y + h <= sheet.height, "box {index} off its page");
        for (other, (other_page, [ox, oy, ow, oh])) in boxes.iter().enumerate().skip(index + 1) {
            if page != other_page || [x, y] == [ox, oy] {
                continue;
            }
            let clear = x + w + padding[0] <= *ox || ox + ow + padding[0] <= *x || y + h + padding[1] <= *oy || oy + oh + padding[1] <= *y;
            assert!(clear, "boxes {index} and {other} too near");
        }
    }
}

#[test]
fn pictures_go_on_one_page_apart_and_the_page_is_as_large_as_they_need() {
    let pictures: Vec<Picture> =
        [(30, 10), (10, 30), (12, 12), (5, 40), (40, 5), (1, 1)].iter().enumerate().map(|(i, (w, h))| solid(*w, *h, i as u8 + 1)).collect();
    let options = PackOptions { max_size: [128, 128], ..PackOptions::default() };
    let (pages, spots) = pack(&pictures, &options).unwrap();
    assert_eq!(pages.len(), 1);
    let boxes = boxes(&pictures, &spots);
    apart(&pages, &boxes, options.padding);
    let (right, bottom) = boxes.iter().fold((0, 0), |(r, b), (_, [x, y, w, h])| (r.max(x + w), b.max(y + h)));
    assert_eq!((pages[0].width, pages[0].height), (right, bottom), "no padding left at the far edges");
    // Each picture's pixels where its spot says.
    for (index, spot) in spots.iter().enumerate() {
        assert_eq!(pages[0].pixel(spot.x, spot.y), [index as u8 + 1, 0, 0, 255]);
    }
}

#[test]
fn what_does_not_fit_goes_on_another_page_and_what_never_fits_is_refused() {
    let pictures = vec![solid(60, 60, 1), solid(60, 60, 2), solid(60, 60, 3)];
    let options = PackOptions { max_size: [100, 100], ..PackOptions::default() };
    let (pages, spots) = pack(&pictures, &options).unwrap();
    assert_eq!((pages.len(), spots.iter().map(|spot| spot.page).collect::<Vec<_>>()), (3, vec![0, 1, 2]));
    assert_eq!(pack(&[solid(10, 10, 1), solid(101, 5, 2)], &options), Err(1));
}

#[test]
fn pictures_alike_share_a_spot() {
    let pictures = vec![solid(8, 8, 1), solid(8, 8, 2), solid(8, 8, 1)];
    let (_, spots) = pack(&pictures, &PackOptions::default()).unwrap();
    assert_eq!(spots[0], spots[2]);
    assert_ne!(spots[0], spots[1]);
    let (_, spots) = pack(&pictures, &PackOptions { alias: false, ..PackOptions::default() }).unwrap();
    assert_ne!(spots[0], spots[2]);
}

#[test]
fn a_picture_is_turned_a_quarter_clockwise_where_only_that_fits() {
    // Its top row red, its left column green: turned, the top is the right column.
    let mut tall = solid(3, 12, 0);
    for x in 0..3 {
        tall.set(x, 0, [255, 0, 0, 255]);
    }
    for y in 1..12 {
        tall.set(0, y, [0, 255, 0, 255]);
    }
    let options = PackOptions { max_size: [16, 4], padding: [0, 0], rotation: true, ..PackOptions::default() };
    let (pages, spots) = pack(std::slice::from_ref(&tall), &options).unwrap();
    assert!(spots[0].rotated);
    assert_eq!((pages[0].width, pages[0].height), (12, 3));
    assert_eq!(pages[0].pixel(11, 1), [255, 0, 0, 255], "the top on the right");
    assert_eq!(pages[0].pixel(5, 0), [0, 255, 0, 255], "the left along the top");
    assert_eq!(pack(&[tall], &PackOptions { rotation: false, ..options }), Err(0));
}

#[test]
fn edges_are_repeated_out_and_the_padding_kept_at_the_page_edge() {
    let mut picture = solid(2, 2, 9);
    picture.set(0, 0, [1, 2, 3, 255]);
    let options = PackOptions { extrude: 1, edge_padding: true, padding: [3, 3], ..PackOptions::default() };
    let (pages, spots) = pack(&[picture], &options).unwrap();
    // 3 of padding, 1 of edge, the picture, 1 of edge, 3 of padding.
    assert_eq!((spots[0].x, spots[0].y, pages[0].width, pages[0].height), (4, 4, 10, 10));
    assert_eq!(pages[0].pixel(3, 3), [1, 2, 3, 255], "the corner repeated");
    assert_eq!(pages[0].pixel(6, 4), [9, 0, 0, 255], "the right edge repeated");
    assert_eq!(pages[0].pixel(2, 2), [0; 4]);
}

#[test]
fn pages_can_be_powers_of_two_square_and_premultiplied() {
    let options = PackOptions { power_of_two: true, square: true, premultiplied: true, ..PackOptions::default() };
    let half = Picture { width: 20, height: 9, pixels: vec![[200, 100, 50, 128]; 180] };
    let (pages, _) = pack(&[half], &options).unwrap();
    assert_eq!((pages[0].width, pages[0].height), (32, 32));
    assert_eq!(pages[0].pixel(0, 0), [100, 50, 25, 128]);
}

#[test]
fn a_picture_is_trimmed_and_scaled() {
    let mut picture = Picture::new(10, 6);
    picture.set(2, 1, [10, 10, 10, 1]);
    picture.set(7, 4, [10, 10, 10, 200]);
    assert_eq!(picture.opaque_bounds(0), Some([2, 1, 6, 4]));
    assert_eq!(picture.opaque_bounds(1), Some([7, 4, 1, 1]), "the faint pixel is under the threshold");
    assert_eq!(Picture::new(3, 3).opaque_bounds(0), None);

    // Halved, a pixel next to clear ones keeps its colour and is half as opaque.
    let mut two = Picture::new(2, 2);
    two.set(0, 0, [200, 0, 0, 255]);
    two.set(1, 0, [200, 0, 0, 255]);
    let one = two.scaled(0.5);
    assert_eq!((one.width, one.height, one.pixel(0, 0)), (1, 1, [200, 0, 0, 127]));
}
