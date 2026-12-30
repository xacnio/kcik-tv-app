//! Platform-independent pixel helpers.

/// Box-downscales BGRA; each output pixel averages a sparse grid of its source block.
pub(crate) fn average(rows: &[u8], pitch: usize, src_w: u32, src_h: u32, width: u32, height: u32) -> Vec<u8> {
    let mut out = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        let (y0, y1) = (y * src_h / height, ((y + 1) * src_h / height).max(y * src_h / height + 1));
        for x in 0..width {
            let (x0, x1) = (x * src_w / width, ((x + 1) * src_w / width).max(x * src_w / width + 1));
            let (step_x, step_y) = (((x1 - x0) / 8).max(1), ((y1 - y0) / 8).max(1));
            let mut sum = [0u64; 3];
            let mut count = 0u64;
            let mut sy = y0;
            while sy < y1.min(src_h) {
                let mut sx = x0;
                while sx < x1.min(src_w) {
                    let at = sy as usize * pitch + sx as usize * 4;
                    for (channel, total) in sum.iter_mut().enumerate() {
                        *total += rows[at + channel] as u64;
                    }
                    count += 1;
                    sx += step_x;
                }
                sy += step_y;
            }
            let at = ((y * width + x) * 4) as usize;
            for channel in 0..3 {
                out[at + channel] = (sum[channel] / count.max(1)) as u8;
            }
            out[at + 3] = 255;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::average;

    #[test]
    fn averages_blocks() {
        // 4x2 source: left half blue 200, right half red 100; pitch with padding.
        let pitch = 20;
        let mut rows = vec![0u8; pitch * 2];
        for y in 0..2 {
            for x in 0..4 {
                let at = y * pitch + x * 4;
                if x < 2 {
                    rows[at] = 200;
                } else {
                    rows[at + 2] = 100;
                }
            }
        }
        let out = average(&rows, pitch, 4, 2, 2, 1);
        assert_eq!(&out[..4], &[200, 0, 0, 255]);
        assert_eq!(&out[4..], &[0, 0, 100, 255]);
    }
}
