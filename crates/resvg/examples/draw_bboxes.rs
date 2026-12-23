// Copyright 2017 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if !(args.len() == 3 || args.len() == 5) {
        println!(
            "Usage:\n\
             \tdraw_bboxes <in-svg> <out-png>\n\
             \tdraw_bboxes <in-svg> <out-png> -z ZOOM"
        );
        return;
    }

    let zoom = if args.len() == 5 {
        args[4].parse::<f32>().expect("not a float")
    } else {
        1.0
    };

    let opt = usvg::Options {
        // Get file's absolute directory.
        resources_dir: std::fs::canonicalize(&args[1])
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf())),
        ..usvg::Options::default()
    };

    let font_resolver = usvg::FontdbResolver::system();
    let resolvers = usvg::Resolvers {
        font: &font_resolver,
        ..usvg::Resolvers::default()
    };

    let svg_data = std::fs::read(&args[1]).unwrap();
    let tree = usvg::Tree::from_data(&svg_data, &opt, &resolvers).unwrap();

    let mut bboxes = Vec::new();
    let mut stroke_bboxes = Vec::new();
    collect_bboxes(tree.root(), &mut bboxes, &mut stroke_bboxes);

    let pixmap_size = tree.size().to_int_size().scale_by(zoom).unwrap();
    let mut pixmap = resvg::Pixmap::new(pixmap_size.width(), pixmap_size.height()).unwrap();
    let render_ts = usvg::Transform::from_scale(zoom, zoom);
    resvg::render(&tree, render_ts, &mut pixmap.as_mut());

    draw_rects(&mut pixmap, &bboxes, zoom, [255, 0, 0, 127]);
    draw_rects(&mut pixmap, &stroke_bboxes, zoom, [0, 200, 0, 127]);

    pixmap.save_png(&args[2]).unwrap();
}

fn draw_rects(pixmap: &mut resvg::Pixmap, rects: &[usvg::Rect], zoom: f32, color: [u8; 4]) {
    let a = color[3];
    let premult = |c: u8| -> u8 {
        let prod = u32::from(c) * u32::from(a) + 128;
        ((prod + (prod >> 8)) >> 8) as u8
    };
    let src = [premult(color[0]), premult(color[1]), premult(color[2]), a];
    let (w, h) = (pixmap.width() as i32, pixmap.height() as i32);
    let data = pixmap.data_mut();

    let mut blend = |x: i32, y: i32| {
        if x < 0 || y < 0 || x >= w || y >= h {
            return;
        }
        let i = (y as usize * w as usize + x as usize) * 4;
        let inv = 255u32 - u32::from(src[3]);
        for c in 0..4 {
            let d = u32::from(data[i + c]);
            data[i + c] = (u32::from(src[c]) + (d * inv + 127) / 255) as u8;
        }
    };

    for r in rects {
        let x0 = (r.left() * zoom).round() as i32;
        let y0 = (r.top() * zoom).round() as i32;
        let x1 = (r.right() * zoom).round() as i32;
        let y1 = (r.bottom() * zoom).round() as i32;
        for x in x0..=x1 {
            blend(x, y0);
            blend(x, y1);
        }
        for y in y0..=y1 {
            blend(x0, y);
            blend(x1, y);
        }
    }
}

fn collect_bboxes(
    parent: &usvg::Group,
    bboxes: &mut Vec<usvg::Rect>,
    stroke_bboxes: &mut Vec<usvg::Rect>,
) {
    for node in parent.children() {
        if let usvg::Node::Group(group) = node {
            collect_bboxes(group, bboxes, stroke_bboxes);
        }

        let Some(bbox) = node.abs_bounding_box() else {
            continue;
        };
        bboxes.push(bbox);

        if let Some(stroke_bbox) = node.abs_stroke_bounding_box() {
            if bbox != stroke_bbox {
                stroke_bboxes.push(stroke_bbox);
            }
        }
    }
}
