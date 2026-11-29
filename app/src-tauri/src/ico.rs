//! Reads one size out of an .ico, for the PC's tray. Tauri's own loader takes the largest entry
//! of an .ico, which the shell would then shrink and blur; the tray wants the exact small size.
//! The icons here are the ones render-icons.sh writes: 32-bit BMP entries.

/// The RGBA pixels, width and height of the entry that is `size` px wide, or else the smallest
/// one larger than it. `None` for anything this does not read.
pub fn rgba_at(ico: &[u8], size: u32) -> Option<(Vec<u8>, u32, u32)> {
    let u16_at = |o: usize| ico.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
    let u32_at = |o: usize| ico.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let count = u16_at(4)?;
    // (width, data offset, data length); a width byte of 0 means 256.
    let mut best: Option<(u32, usize, usize)> = None;
    for i in 0..count {
        let at = 6 + i * 16;
        let w = match *ico.get(at)? {
            0 => 256,
            w => w as u32,
        };
        if w < size || best.is_some_and(|(bw, _, _)| bw <= w) {
            continue;
        }
        best = Some((w, u32_at(at + 12)?, u32_at(at + 8)?));
    }
    let (w, off, len) = best?;
    let data = ico.get(off..off.checked_add(len)?)?;
    // A BITMAPINFOHEADER: width, then twice the height (the colour rows and a mask), 32 bits.
    if u32::from_le_bytes(data.get(0..4)?.try_into().ok()?) != 40 || u16::from_le_bytes(data.get(14..16)?.try_into().ok()?) != 32 {
        return None;
    }
    let h = w as usize;
    let rows = data.get(40..40 + h * h * 4)?;
    let mut rgba = Vec::with_capacity(h * h * 4);
    // Rows are stored bottom-up, as BGRA.
    for y in (0..h).rev() {
        for px in rows[y * h * 4..(y + 1) * h * 4].chunks_exact(4) {
            rgba.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
    }
    Some((rgba, w, w))
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDLE: &[u8] = include_bytes!("../icons/tray-idle.ico");

    #[test]
    fn picks_the_exact_size_or_the_next_one_up() {
        for (ask, got) in [(16, 16), (24, 24), (32, 32), (40, 40), (17, 20), (1, 16)] {
            let (rgba, w, h) = rgba_at(IDLE, ask).unwrap();
            assert_eq!((w, h), (got, got), "asked for {ask}");
            assert_eq!(rgba.len(), (w * h * 4) as usize);
        }
        // Nothing that big in it.
        assert!(rgba_at(IDLE, 64).is_none());
    }

    #[test]
    fn the_right_half_is_grey_and_the_corner_clear() {
        let (rgba, w, _) = rgba_at(IDLE, 32).unwrap();
        let px = |x: usize, y: usize| &rgba[(y * w as usize + x) * 4..][..4];
        // Away from the pointer: the right half's middle-right, not blue (R, G and B close).
        let p = px(28, 16);
        assert_eq!(p[3], 255);
        assert!((p[0] as i32 - p[2] as i32).abs() < 20, "{p:?}");
        // Top is the top: the pointer (white) is up there, not in the bottom-left.
        assert_eq!(&px(11, 12)[..3], &[255, 255, 255]);
        assert_ne!(&px(11, 29)[..3], &[255, 255, 255]);
        // The rounded corner is see-through.
        assert_eq!(px(0, 0)[3], 0);
    }
}
