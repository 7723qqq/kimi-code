//! Port of `apps/desktop/src/renderer/screenshot/loupe-pixels.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/screenshot/loupe-pixels.ts";
pub const TS_LINES: usize = 26;
pub const LOUPE_PIXELS: usize = 17;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

pub trait LoupeContext {
    fn clear_rect(&mut self, x: f64, y: f64, w: f64, h: f64);
    fn fill_style(&mut self, style: &str);
    fn fill_rect(&mut self, x: f64, y: f64, w: f64, h: f64);
    fn draw_image(&mut self, frame: &impl FrameImage, sx: f64, sy: f64, sw: f64, sh: f64, dx: f64, dy: f64, dw: f64, dh: f64);
    fn read_pixel(&self, x: usize, y: usize) -> [u8; 4];
}

pub trait FrameImage {}

pub trait LoupeTile {
    type Context: LoupeContext;
    fn canvas_size(&self) -> (u32, u32);
    fn context(&mut self) -> &mut Self::Context;
}

pub fn create_loupe_tile<T: LoupeTile>(tile: T) -> Result<T, &'static str> {
    let (w, h) = tile.canvas_size();
    if w as usize != LOUPE_PIXELS || h as usize != LOUPE_PIXELS {
        return Err("loupe-tile-context-unavailable");
    }
    Ok(tile)
}

pub fn read_loupe_tile(frame: &impl FrameImage, current: Point, tile: &mut impl LoupeTile) -> [u8; 4] {
    let radius = (LOUPE_PIXELS as f64 - 1.0) / 2.0;
    let px = LOUPE_PIXELS as f64;
    let ctx = tile.context();
    ctx.clear_rect(0.0, 0.0, px, px);
    ctx.fill_style("#171717");
    ctx.fill_rect(0.0, 0.0, px, px);
    ctx.draw_image(frame, current.x as f64 - radius, current.y as f64 - radius, px, px, 0.0, 0.0, px, px);
    let center = ((radius as usize) * LOUPE_PIXELS + radius as usize) * 4;
    let pixel = center / 4;
    ctx.read_pixel(pixel % LOUPE_PIXELS, pixel / LOUPE_PIXELS)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Frame;
    impl FrameImage for Frame {}
    struct Ctx {
        ops: Vec<String>,
        center: [u8; 4],
    }
    impl LoupeContext for Ctx {
        fn clear_rect(&mut self, _: f64, _: f64, _: f64, _: f64) { self.ops.push("clear".into()); }
        fn fill_style(&mut self, s: &str) { self.ops.push(format!("style:{s}")); }
        fn fill_rect(&mut self, _: f64, _: f64, _: f64, _: f64) { self.ops.push("fill".into()); }
        fn draw_image(&mut self, _: &impl FrameImage, sx: f64, sy: f64, sw: f64, sh: f64, _: f64, _: f64, _: f64, _: f64) {
            self.ops.push(format!("draw:{sx},{sy},{sw},{sh}"));
        }
        fn read_pixel(&self, x: usize, y: usize) -> [u8; 4] {
            assert_eq!((x, y), (8, 8));
            self.center
        }
    }
    struct Tile(Ctx);
    impl LoupeTile for Tile {
        type Context = Ctx;
        fn canvas_size(&self) -> (u32, u32) { (17, 17) }
        fn context(&mut self) -> &mut Ctx { &mut self.0 }
    }

    #[core::prelude::v1::test]
    fn reads_center_pixel() {
        let tile = create_loupe_tile(Tile(Ctx { ops: vec![], center: [1, 2, 3, 4] })).unwrap();
        let mut tile = tile;
        let pixel = read_loupe_tile(&Frame, Point { x: 10, y: 20 }, &mut tile);
        assert_eq!(pixel, [1, 2, 3, 4]);
        assert_eq!(tile.0.ops[0], "clear");
        assert_eq!(tile.0.ops[1], "style:#171717");
        assert_eq!(tile.0.ops[2], "fill");
        assert_eq!(tile.0.ops[3], "draw:2,12,17,17");
    }
}