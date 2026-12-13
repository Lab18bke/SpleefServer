use std::collections::{BTreeMap, HashMap};

const UNITS_PER_PIXEL: i32 = 128;
const FAMILY_NAME: &str = "SpleefServer Minecraft";
const POSTSCRIPT_NAME: &str = "SpleefServerMinecraft-Regular";

pub struct BitmapProvider {
    pub image: image::RgbaImage,
    pub rows: Vec<Vec<char>>,
    pub ascent: i32,
    pub height: i32,
}

struct Glyph {
    advance: u16,
    contours: Vec<Vec<(i32, i32)>>,
}

pub fn parse_providers(json: &str) -> Vec<(String, i32, i32, Vec<Vec<char>>)> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    value
        .get("providers")
        .and_then(|providers| providers.as_array())
        .map(|providers| {
            providers
                .iter()
                .filter(|provider| provider.get("type").and_then(|t| t.as_str()) == Some("bitmap"))
                .filter_map(|provider| {
                    let file = provider.get("file")?.as_str()?.to_owned();
                    let ascent = provider.get("ascent").and_then(|a| a.as_i64()).unwrap_or(7) as i32;
                    let height = provider.get("height").and_then(|h| h.as_i64()).unwrap_or(8) as i32;
                    let rows = provider
                        .get("chars")?
                        .as_array()?
                        .iter()
                        .filter_map(|row| row.as_str().map(|text| text.chars().collect::<Vec<char>>()))
                        .collect();
                    Some((file, ascent, height, rows))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn trace_glyph(pixels: &[Vec<bool>], ascent: i32) -> Vec<Vec<(i32, i32)>> {
    let height = pixels.len() as i32;
    let width = pixels.first().map(|row| row.len()).unwrap_or(0) as i32;
    let filled = |x: i32, y: i32| x >= 0 && y >= 0 && x < width && y < height && pixels[y as usize][x as usize];
    let mut edges: HashMap<(i32, i32), Vec<(i32, i32)>> = HashMap::new();
    for y in 0..height {
        for x in 0..width {
            if !filled(x, y) {
                continue;
            }
            let top = ascent - y;
            let bottom = ascent - y - 1;
            if !filled(x, y - 1) {
                edges.entry((x, top)).or_default().push((x + 1, top));
            }
            if !filled(x + 1, y) {
                edges.entry((x + 1, top)).or_default().push((x + 1, bottom));
            }
            if !filled(x, y + 1) {
                edges.entry((x + 1, bottom)).or_default().push((x, bottom));
            }
            if !filled(x - 1, y) {
                edges.entry((x, bottom)).or_default().push((x, top));
            }
        }
    }
    let mut contours = Vec::new();
    loop {
        let Some(start) = edges.iter().find(|(_, targets)| !targets.is_empty()).map(|(point, _)| *point) else {
            break;
        };
        let mut contour = vec![start];
        let mut current = start;
        loop {
            let Some(targets) = edges.get_mut(&current) else { break };
            let Some(next) = targets.pop() else { break };
            if next == start {
                break;
            }
            contour.push(next);
            current = next;
        }
        contours.push(simplify(contour));
    }
    contours
        .into_iter()
        .filter(|contour| contour.len() >= 3)
        .map(|contour| contour.into_iter().map(|(x, y)| (x * UNITS_PER_PIXEL, y * UNITS_PER_PIXEL)).collect())
        .collect()
}

fn simplify(points: Vec<(i32, i32)>) -> Vec<(i32, i32)> {
    let count = points.len();
    if count < 4 {
        return points;
    }
    (0..count)
        .filter(|&index| {
            let previous = points[(index + count - 1) % count];
            let current = points[index];
            let next = points[(index + 1) % count];
            let collinear = (previous.0 == current.0 && current.0 == next.0) || (previous.1 == current.1 && current.1 == next.1);
            !collinear
        })
        .map(|index| points[index])
        .collect()
}

fn build_glyphs(providers: &[BitmapProvider]) -> BTreeMap<u32, Glyph> {
    let mut glyphs = BTreeMap::new();
    for provider in providers {
        let columns = provider.rows.iter().map(|row| row.len()).max().unwrap_or(0) as u32;
        if columns == 0 || provider.rows.is_empty() {
            continue;
        }
        let cell_width = provider.image.width() / columns;
        let cell_height = provider.image.height() / provider.rows.len() as u32;
        if cell_width == 0 || cell_height == 0 {
            continue;
        }
        let scale = cell_height as f32 / provider.height as f32;
        for (row_index, row) in provider.rows.iter().enumerate() {
            for (column_index, character) in row.iter().enumerate() {
                let code = *character as u32;
                if code == 0 || glyphs.contains_key(&code) {
                    continue;
                }
                let origin_x = column_index as u32 * cell_width;
                let origin_y = row_index as u32 * cell_height;
                let mut pixels = vec![vec![false; cell_width as usize]; cell_height as usize];
                let mut rightmost: Option<u32> = None;
                for y in 0..cell_height {
                    for x in 0..cell_width {
                        if provider.image.get_pixel(origin_x + x, origin_y + y)[3] > 127 {
                            pixels[y as usize][x as usize] = true;
                            rightmost = Some(rightmost.map_or(x, |current| current.max(x)));
                        }
                    }
                }
                if scale != 1.0 {
                    continue;
                }
                let advance = match (code, rightmost) {
                    (32, _) => 4,
                    (_, Some(right)) => right as i32 + 2,
                    (_, None) => continue,
                };
                glyphs.insert(
                    code,
                    Glyph {
                        advance: (advance * UNITS_PER_PIXEL) as u16,
                        contours: if code == 32 { Vec::new() } else { trace_glyph(&pixels, provider.ascent) },
                    },
                );
            }
        }
    }
    glyphs.entry(32).or_insert(Glyph { advance: (4 * UNITS_PER_PIXEL) as u16, contours: Vec::new() });
    glyphs
}

struct Writer(Vec<u8>);

impl Writer {
    fn new() -> Self {
        Self(Vec::new())
    }
    fn u8(&mut self, value: u8) {
        self.0.push(value);
    }
    fn u16(&mut self, value: u16) {
        self.0.extend(value.to_be_bytes());
    }
    fn i16(&mut self, value: i16) {
        self.0.extend(value.to_be_bytes());
    }
    fn u32(&mut self, value: u32) {
        self.0.extend(value.to_be_bytes());
    }
    fn i64(&mut self, value: i64) {
        self.0.extend(value.to_be_bytes());
    }
    fn bytes(&mut self, value: &[u8]) {
        self.0.extend(value);
    }
    fn pad4(&mut self) {
        while self.0.len() % 4 != 0 {
            self.0.push(0);
        }
    }
}

fn checksum(data: &[u8]) -> u32 {
    let mut sum: u32 = 0;
    for chunk in data.chunks(4) {
        let mut word = [0u8; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        sum = sum.wrapping_add(u32::from_be_bytes(word));
    }
    sum
}

pub fn build_font(providers: &[BitmapProvider]) -> Option<Vec<u8>> {
    let glyph_map = build_glyphs(providers);
    if glyph_map.len() < 40 {
        return None;
    }
    let ascent = providers.first().map(|p| p.ascent).unwrap_or(7) * UNITS_PER_PIXEL;
    let descent = UNITS_PER_PIXEL;
    let units_per_em = (ascent + descent) as u16;

    let notdef = Glyph { advance: (4 * UNITS_PER_PIXEL) as u16, contours: Vec::new() };
    let codes: Vec<u32> = glyph_map.keys().copied().filter(|code| *code <= 0xFFFF).collect();
    let mut ordered: Vec<&Glyph> = vec![&notdef];
    ordered.extend(codes.iter().map(|code| &glyph_map[code]));
    let glyph_count = ordered.len() as u16;

    let mut glyf = Writer::new();
    let mut loca: Vec<u32> = Vec::with_capacity(ordered.len() + 1);
    let (mut x_min, mut y_min, mut x_max, mut y_max) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    let (mut max_points, mut max_contours) = (0u16, 0u16);
    let mut left_bearings = Vec::with_capacity(ordered.len());
    let mut min_rsb = i32::MAX;
    let mut max_extent = i32::MIN;
    for glyph in &ordered {
        loca.push(glyf.0.len() as u32);
        if glyph.contours.is_empty() {
            left_bearings.push(0i16);
            continue;
        }
        let points: Vec<(i32, i32)> = glyph.contours.iter().flatten().copied().collect();
        let gx_min = points.iter().map(|p| p.0).min().unwrap_or(0);
        let gx_max = points.iter().map(|p| p.0).max().unwrap_or(0);
        let gy_min = points.iter().map(|p| p.1).min().unwrap_or(0);
        let gy_max = points.iter().map(|p| p.1).max().unwrap_or(0);
        x_min = x_min.min(gx_min);
        x_max = x_max.max(gx_max);
        y_min = y_min.min(gy_min);
        y_max = y_max.max(gy_max);
        min_rsb = min_rsb.min(glyph.advance as i32 - gx_max);
        max_extent = max_extent.max(gx_max);
        left_bearings.push(gx_min as i16);
        max_points = max_points.max(points.len() as u16);
        max_contours = max_contours.max(glyph.contours.len() as u16);

        glyf.i16(glyph.contours.len() as i16);
        glyf.i16(gx_min as i16);
        glyf.i16(gy_min as i16);
        glyf.i16(gx_max as i16);
        glyf.i16(gy_max as i16);
        let mut end = 0usize;
        for contour in &glyph.contours {
            end += contour.len();
            glyf.u16((end - 1) as u16);
        }
        glyf.u16(0);
        for _ in &points {
            glyf.u8(0x01);
        }
        let mut previous = 0;
        for point in &points {
            glyf.i16((point.0 - previous) as i16);
            previous = point.0;
        }
        previous = 0;
        for point in &points {
            glyf.i16((point.1 - previous) as i16);
            previous = point.1;
        }
        glyf.pad4();
    }
    loca.push(glyf.0.len() as u32);
    if x_min == i32::MAX {
        return None;
    }

    let mut loca_table = Writer::new();
    for offset in &loca {
        loca_table.u32(*offset);
    }

    let mut hmtx = Writer::new();
    for (glyph, bearing) in ordered.iter().zip(&left_bearings) {
        hmtx.u16(glyph.advance);
        hmtx.i16(*bearing);
    }
    let advance_max = ordered.iter().map(|g| g.advance).max().unwrap_or(0);
    let average_advance = (ordered.iter().map(|g| g.advance as u32).sum::<u32>() / ordered.len() as u32) as i16;

    let mut head = Writer::new();
    head.u32(0x0001_0000);
    head.u32(0x0001_0000);
    head.u32(0);
    head.u32(0x5F0F_3CF5);
    head.u16(0x000B);
    head.u16(units_per_em);
    head.i64(0);
    head.i64(0);
    head.i16(x_min as i16);
    head.i16(y_min as i16);
    head.i16(x_max as i16);
    head.i16(y_max as i16);
    head.u16(0);
    head.u16(8);
    head.i16(2);
    head.i16(1);
    head.i16(0);

    let mut hhea = Writer::new();
    hhea.u32(0x0001_0000);
    hhea.i16(ascent as i16);
    hhea.i16(-(descent as i16));
    hhea.i16(UNITS_PER_PIXEL as i16);
    hhea.u16(advance_max);
    hhea.i16(0);
    hhea.i16(min_rsb.min(0) as i16);
    hhea.i16(max_extent as i16);
    hhea.i16(1);
    hhea.i16(0);
    hhea.i16(0);
    for _ in 0..4 {
        hhea.i16(0);
    }
    hhea.i16(0);
    hhea.u16(glyph_count);

    let mut maxp = Writer::new();
    maxp.u32(0x0001_0000);
    maxp.u16(glyph_count);
    maxp.u16(max_points);
    maxp.u16(max_contours);
    maxp.u16(0);
    maxp.u16(0);
    maxp.u16(2);
    for _ in 0..8 {
        maxp.u16(0);
    }

    let first_char = codes.first().copied().unwrap_or(32) as u16;
    let last_char = codes.last().copied().unwrap_or(126) as u16;
    let mut os2 = Writer::new();
    os2.u16(4);
    os2.i16(average_advance);
    os2.u16(400);
    os2.u16(5);
    os2.u16(0);
    for value in [650, 600, 0, 75, 650, 600, 0, 350] {
        os2.i16(value);
    }
    os2.i16(UNITS_PER_PIXEL as i16);
    os2.i16((3 * UNITS_PER_PIXEL) as i16);
    os2.i16(0);
    os2.bytes(&[0u8; 10]);
    os2.u32(0x0000_0003);
    os2.u32(0);
    os2.u32(0);
    os2.u32(0);
    os2.bytes(b"SPLF");
    os2.u16(0x0040);
    os2.u16(first_char);
    os2.u16(last_char);
    os2.i16(ascent as i16);
    os2.i16(-(descent as i16));
    os2.i16(UNITS_PER_PIXEL as i16);
    os2.u16(y_max.max(ascent) as u16);
    os2.u16((-y_min).max(descent) as u16);
    os2.u32(0x0000_0001);
    os2.u32(0);
    os2.i16((5 * UNITS_PER_PIXEL) as i16);
    os2.i16((7 * UNITS_PER_PIXEL) as i16);
    os2.u16(0);
    os2.u16(32);
    os2.u16(1);

    let mut merged: Vec<(u16, u16, u16)> = Vec::new();
    for (index, code) in codes.iter().enumerate() {
        let glyph = (index + 1) as u16;
        let code = *code as u16;
        if let Some((segment_start, segment_end, first_glyph)) = merged.last_mut() {
            if *segment_end + 1 == code && *first_glyph + (code - *segment_start) == glyph {
                *segment_end = code;
                continue;
            }
        }
        merged.push((code, code, glyph));
    }
    merged.push((0xFFFF, 0xFFFF, 0));
    let segment_count = merged.len() as u16;
    let mut segment_power = 1u16;
    let mut entry_selector = 0u16;
    while segment_power * 2 <= segment_count {
        segment_power *= 2;
        entry_selector += 1;
    }
    let search_range = segment_power * 2;
    let mut subtable = Writer::new();
    subtable.u16(4);
    subtable.u16(16 + 8 * segment_count);
    subtable.u16(0);
    subtable.u16(segment_count * 2);
    subtable.u16(search_range);
    subtable.u16(entry_selector);
    subtable.u16(segment_count * 2 - search_range);
    for (_, end, _) in &merged {
        subtable.u16(*end);
    }
    subtable.u16(0);
    for (start, _, _) in &merged {
        subtable.u16(*start);
    }
    for (start, _, glyph) in &merged {
        let delta = if *start == 0xFFFF { 1u16 } else { glyph.wrapping_sub(*start) };
        subtable.u16(delta);
    }
    for _ in &merged {
        subtable.u16(0);
    }
    let mut cmap = Writer::new();
    cmap.u16(0);
    cmap.u16(1);
    cmap.u16(3);
    cmap.u16(1);
    cmap.u32(12);
    cmap.bytes(&subtable.0);

    let names: [(u16, &str); 5] = [
        (1, FAMILY_NAME),
        (2, "Regular"),
        (3, POSTSCRIPT_NAME),
        (4, FAMILY_NAME),
        (6, POSTSCRIPT_NAME),
    ];
    let mut name = Writer::new();
    let mut storage = Writer::new();
    name.u16(0);
    name.u16(names.len() as u16);
    name.u16((6 + 12 * names.len()) as u16);
    for (id, text) in names {
        let encoded: Vec<u8> = text.encode_utf16().flat_map(|unit| unit.to_be_bytes()).collect();
        name.u16(3);
        name.u16(1);
        name.u16(0x0409);
        name.u16(id);
        name.u16(encoded.len() as u16);
        name.u16(storage.0.len() as u16);
        storage.bytes(&encoded);
    }
    name.bytes(&storage.0);

    let mut post = Writer::new();
    post.u32(0x0003_0000);
    post.u32(0);
    post.i16(-(UNITS_PER_PIXEL as i16));
    post.i16(UNITS_PER_PIXEL as i16);
    post.u32(0);
    post.u32(0);
    post.u32(0);
    post.u32(0);
    post.u32(0);

    let tables: Vec<(&[u8; 4], Vec<u8>)> = vec![
        (b"OS/2", os2.0),
        (b"cmap", cmap.0),
        (b"glyf", glyf.0),
        (b"head", head.0),
        (b"hhea", hhea.0),
        (b"hmtx", hmtx.0),
        (b"loca", loca_table.0),
        (b"maxp", maxp.0),
        (b"name", name.0),
        (b"post", post.0),
    ];
    let table_count = tables.len() as u16;
    let mut power = 1u16;
    let mut selector = 0u16;
    while power * 2 <= table_count {
        power *= 2;
        selector += 1;
    }
    let mut font = Writer::new();
    font.u32(0x0001_0000);
    font.u16(table_count);
    font.u16(power * 16);
    font.u16(selector);
    font.u16(table_count * 16 - power * 16);
    let mut offset = 12 + 16 * tables.len() as u32;
    let mut head_offset = 0usize;
    for (tag, data) in &tables {
        font.bytes(*tag);
        font.u32(checksum(data));
        font.u32(offset);
        font.u32(data.len() as u32);
        if *tag == b"head" {
            head_offset = offset as usize;
        }
        offset += ((data.len() + 3) / 4 * 4) as u32;
    }
    for (_, data) in &tables {
        font.bytes(data);
        font.pad4();
    }
    let adjustment = 0xB1B0_AFBAu32.wrapping_sub(checksum(&font.0));
    font.0[head_offset + 8..head_offset + 12].copy_from_slice(&adjustment.to_be_bytes());
    Some(font.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traces_square_with_hole() {
        let pixels = vec![
            vec![true, true, true],
            vec![true, false, true],
            vec![true, true, true],
        ];
        let contours = trace_glyph(&pixels, 3);
        assert_eq!(contours.len(), 2);
        assert!(contours.iter().all(|contour| contour.len() == 4));
    }

    #[test]
    fn builds_valid_font_structure() {
        let mut image = image::RgbaImage::new(128, 128);
        let mut rows = Vec::new();
        for row in 0..16u32 {
            let mut chars = Vec::new();
            for column in 0..16u32 {
                let code = row * 16 + column;
                chars.push(char::from_u32(code).unwrap_or('\0'));
                if (33..127).contains(&code) {
                    for y in 1..7 {
                        for x in 0..(1 + code % 5) {
                            image.put_pixel(column * 8 + x, row * 8 + y, image::Rgba([255, 255, 255, 255]));
                        }
                    }
                }
            }
            rows.push(chars);
        }
        let font = build_font(&[BitmapProvider { image, rows, ascent: 7, height: 8 }]).expect("font");
        assert_eq!(&font[0..4], &[0, 1, 0, 0]);
        assert_eq!(checksum(&font), 0xB1B0_AFBA);
    }
}
