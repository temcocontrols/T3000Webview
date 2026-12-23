//! Glyph pixels returned by font extraction must be the glyph's own bitmap.
//!
//! `process_font` in `api/src/eez_studio/font_extract.rs` is what
//! `POST /api/eez-studio/extract-font` calls. That route does not authenticate.
//! The handler passes the posted font, pixel size, bpp, and code points through
//! and copies each glyph's `pixels` into the JSON body.
//!
//! A blank monochrome glyph has a FreeType buffer of zeros whose stride is
//! shorter than the pixel width. Every sample the handler returns has to be
//! zero — the only value those bits can produce — or the glyph has to be
//! rejected. A nonzero sample was read from past the bitmap.

#[cfg(test)]
#[path = "../../../src/eez_studio/font_extract.rs"]
mod font_extract;

#[cfg(test)]
mod tests {
    use super::font_extract;

    use std::sync::Mutex;

    const SENTINEL: u8 = 0xA5;

    fn heap_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: Mutex<()> = Mutex::new(());
        LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Hold earlier chunks of this size, then free a hole that sits directly
    /// in front of a live block of marker bytes. The next bitmap allocation
    /// can reuse that hole; if it does not, the over-read still has to cross
    /// whatever heap bytes follow the bitmap.
    struct AdjacentSentinel {
        _held: Vec<Vec<u8>>,
        _fences: Vec<Vec<u8>>,
    }

    fn plant_bytes_after_bitmap_hole(bitmap_bytes: usize, span: usize) -> AdjacentSentinel {
        let mut held = Vec::new();
        for _ in 0..32 {
            held.push(vec![0u8; bitmap_bytes]);
        }
        const PAIRS: usize = 7;
        let mut holes = Vec::with_capacity(PAIRS);
        let mut fences = Vec::with_capacity(PAIRS);
        for _ in 0..PAIRS {
            holes.push(vec![SENTINEL; bitmap_bytes]);
            fences.push(vec![SENTINEL; span]);
        }
        drop(holes);
        AdjacentSentinel {
            _held: held,
            _fences: fences,
        }
    }

    fn bdf_font(width: usize, height: usize, depth: u8, rows: &[Vec<u8>]) -> String {
        let bpr = (width * depth as usize + 7) / 8;
        let mut out = format!(
            "STARTFONT 2.1\n\
             FONT test\n\
             SIZE 16 75 75 {depth}\n\
             FONTBOUNDINGBOX {width} {height} 0 0\n\
             STARTPROPERTIES 3\n\
             FONT_ASCENT {height}\n\
             FONT_DESCENT 0\n\
             PIXEL_SIZE 16\n\
             ENDPROPERTIES\n\
             CHARS 1\n\
             STARTCHAR A\n\
             ENCODING 65\n\
             SWIDTH 500 0\n\
             DWIDTH {width} 0\n\
             BBX {width} {height} 0 0\n\
             BITMAP\n"
        );
        assert_eq!(rows.len(), height);
        for row in rows {
            assert_eq!(row.len(), bpr);
            for byte in row {
                out.push_str(&format!("{byte:02X}"));
            }
            out.push('\n');
        }
        out.push_str("ENDCHAR\nENDFONT\n");
        out
    }

    fn flatten_pixels(out: &font_extract::FontExtractOutput) -> Vec<u8> {
        let mut bytes = Vec::new();
        for glyph in &out.font_data.glyphs {
            for row in &glyph.pixels {
                bytes.extend_from_slice(row);
            }
        }
        bytes
    }

    fn extract(font: &str, bpp: u8) -> Result<font_extract::FontExtractOutput, String> {
        let b64 =
            base64::Engine::encode(&base64::engine::general_purpose::STANDARD, font.as_bytes());
        font_extract::process_font(
            &b64, 16.0, bpp, &[65], "probe", true, false, false, true, true,
        )
    }

    fn blank_mono_font() -> (String, usize, usize) {
        const WIDTH: usize = 180;
        const HEIGHT: usize = 47;
        let bpr = (WIDTH + 7) / 8;
        let rows = vec![vec![0u8; bpr]; HEIGHT];
        (bdf_font(WIDTH, HEIGHT, 1, &rows), bpr * HEIGHT, WIDTH * HEIGHT)
    }

    #[test]
    fn blank_monochrome_glyph_does_not_return_bytes_past_the_bitmap() {
        let _guard = heap_lock();
        let (font, bitmap_bytes, copied) = blank_mono_font();

        // bpp 8 copies the oversized slice unchanged. bpp 4 is the route's
        // default and shifts every byte of that same slice. Check both before
        // reporting so a change to only one branch still fails.
        let mut leaks = Vec::new();
        for bpp in [8u8, 4u8] {
            let _planted = plant_bytes_after_bitmap_hole(bitmap_bytes, copied + 256);
            let Ok(out) = extract(&font, bpp) else {
                continue;
            };
            let pixels = flatten_pixels(&out);
            let leaked = pixels.iter().filter(|&&b| b != 0).count();
            if leaked != 0 {
                leaks.push(format!(
                    "bpp {bpp}: blank monochrome glyph returned {leaked} nonzero pixels from past the FreeType bitmap"
                ));
            }
        }
        assert!(leaks.is_empty(), "{}", leaks.join("; "));
    }

    #[test]
    fn gray_glyph_pixels_are_only_the_bitmap_bytes() {
        let _guard = heap_lock();
        let rows = vec![vec![0x11, 0x22, 0x33, 0x44], vec![0x55, 0x66, 0x77, 0x88]];
        let font = bdf_font(4, 2, 8, &rows);
        let out = extract(&font, 8).expect("8-bit gray glyph is accepted");
        assert_eq!(
            flatten_pixels(&out),
            vec![0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88]
        );
    }
}
