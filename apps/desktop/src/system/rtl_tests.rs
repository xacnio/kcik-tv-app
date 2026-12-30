//! Tests for the vendored GPUI's right-to-left text patch (`LineLayout::visual_positions`): glyphs stay in
//! logical order and each wrapped line is reordered visually (bidi rule L2).

use gpui::{
    FontId, GlyphId, LineBidi, LineLayout, Pixels, ShapedGlyph, ShapedRun, WrapBoundary, point, px,
};
use std::sync::Arc;

/// `GlyphId`'s field is private to GPUI; it's a `#[repr(C)]` wrapper around a `u32`.
fn glyph_id(id: u32) -> GlyphId {
    // SAFETY: same size and layout (`#[repr(C)] struct GlyphId(u32)`); any value is valid.
    unsafe { std::mem::transmute::<u32, GlyphId>(id) }
}

/// Glyphs 10 px wide at logical positions 0, 10, 20…, with the given levels.
fn layout(levels: &[u8]) -> LineLayout {
    let glyphs = (0..levels.len())
        .map(|i| ShapedGlyph {
            id: glyph_id(i as u32),
            position: point(px(i as f32 * 10.), px(0.)),
            index: i,
            is_emoji: false,
        })
        .collect();
    LineLayout {
        width: px(levels.len() as f32 * 10.),
        runs: vec![ShapedRun {
            font_id: FontId(0),
            glyphs,
        }],
        len: levels.len(),
        bidi: Some(Arc::new(LineBidi {
            levels: levels.to_vec(),
            advances: vec![px(10.); levels.len()],
            whitespace: vec![false; levels.len()],
            base_level: 0,
        })),
        ..Default::default()
    }
}

fn xs(v: Vec<Pixels>) -> Vec<f32> {
    v.into_iter().map(f32::from).collect()
}

#[test]
fn ltr_lines_have_no_visual_positions() {
    let mut l = layout(&[0, 0]);
    l.bidi = None;
    assert!(l.visual_positions(&[]).is_none());
}

#[test]
fn rtl_run_after_ltr_is_mirrored_in_place() {
    // "ab" + three Arabic letters: the Arabic run reads right to left in its own space.
    assert_eq!(
        xs(layout(&[0, 0, 1, 1, 1]).visual_positions(&[]).unwrap()),
        [0., 10., 40., 30., 20.]
    );
}

#[test]
fn numbers_inside_rtl_stay_left_to_right() {
    // An RTL paragraph: letter, two digits (level 2), letter.
    assert_eq!(
        xs(layout(&[1, 2, 2, 1]).visual_positions(&[]).unwrap()),
        [30., 10., 20., 0.]
    );
}

#[test]
fn each_wrapped_line_is_reordered_on_its_own() {
    let l = layout(&[1, 1, 1, 1]);
    let wraps = [WrapBoundary {
        run_ix: 0,
        glyph_ix: 2,
    }];
    // The first line holds the first two letters (right to left), the second the last two.
    assert_eq!(xs(l.visual_positions(&wraps).unwrap()), [10., 0., 30., 20.]);
}

#[test]
fn trailing_whitespace_of_a_line_takes_the_paragraph_level() {
    // "a" + two Arabic letters + a wrapping space: the space stays at the end instead of opening a gap between
    // "a" and the Arabic.
    let mut l = layout(&[0, 1, 1, 1]);
    l.bidi = Some(Arc::new(LineBidi {
        levels: vec![0, 1, 1, 1],
        advances: vec![px(10.); 4],
        whitespace: vec![false, false, false, true],
        base_level: 0,
    }));
    assert_eq!(xs(l.visual_positions(&[]).unwrap()), [0., 20., 10., 30.]);
}
