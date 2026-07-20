use ab_glyph::{Font, FontRef, PxScale, ScaleFont, VariableFont};
use anyhow::{Context, Result, anyhow};
use clap::{Args, Parser, Subcommand};
use std::fs::File;
use std::io::{Read, Write};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "etfc",
    version = "0.1.0",
    about = "Embedded Text Font (.etf) compiler and inspector"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Compile a font (TTF, OTF, BDF) into a .etf file
    Compile(CompileArgs),
    /// Inspect a font and output statistics
    Inspect(InspectArgs),
    /// Generate GB2312-to-Unicode mapping table source code
    GenGb2312,
}

#[derive(Args)]
struct CompileArgs {
    /// Path to input font file (.ttf, .otf, or .bdf)
    #[arg(short, long)]
    font: PathBuf,

    /// Path to output .etf file
    #[arg(short, long)]
    output: PathBuf,

    /// Optional path to a text file containing characters to include in the subset
    #[arg(short, long)]
    subset: Option<PathBuf>,

    /// Optional comma-separated list of Unicode character ranges (e.g. 0020-007E,4E00-9FFF)
    #[arg(short, long)]
    ranges: Option<String>,

    /// Enable PackBits RLE compression for glyph bitmaps
    #[arg(short, long)]
    compress: bool,

    /// Encoding of the input BDF font (e.g. utf8, gbk, gb2312, shift-jis)
    #[arg(long, default_value = "utf8")]
    encoding: String,

    /// Font size (em size in pixels) for TTF/OTF rasterization
    #[arg(long, default_value = "16")]
    size: u16,

    /// Binarization threshold for TTF/OTF rasterization (0.0 to 1.0)
    #[arg(long, default_value = "0.5")]
    threshold: f32,

    /// Variable font axis setting, repeatable (e.g. --variation wght=400)
    #[arg(long, value_name = "TAG=VALUE")]
    variation: Vec<String>,
}

#[derive(Args)]
struct InspectArgs {
    /// Path to input font file (.ttf, .otf, or .bdf)
    #[arg(short, long)]
    font: PathBuf,

    /// Optional comma-separated list of Unicode character ranges (e.g. 0020-007E,4E00-9FFF)
    #[arg(short, long)]
    ranges: Option<String>,

    /// Enable PackBits RLE compression estimation
    #[arg(short, long)]
    compress: bool,

    /// Encoding of the input BDF font (e.g. utf8, gbk, gb2312, shift-jis)
    #[arg(long, default_value = "utf8")]
    encoding: String,

    /// Font size (em size in pixels) for TTF/OTF size estimation
    #[arg(long, default_value = "16")]
    size: u16,

    /// Variable font axis setting, repeatable (e.g. --variation wght=400)
    #[arg(long, value_name = "TAG=VALUE")]
    variation: Vec<String>,
}

struct RawGlyph {
    code_point: u32,
    width: u16,
    height: u16,
    bearing_x: i16,
    bearing_y: i16,
    advance_x: i16,
    bitmap_data: Vec<u8>, // byte-aligned rows, MSB first
}

struct CompiledFont {
    ascent: u16,
    descent: u16,
    line_gap: u16,
    glyphs: Vec<RawGlyph>, // sorted by code_point
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::GenGb2312 => {
            let mut out = String::new();
            out.push_str("/// GB2312 to Unicode mapping table.\n");
            out.push_str("/// Map EUC-CN zone/cell indexes to Unicode.\n");
            out.push_str("#[rustfmt::skip]\n");
            out.push_str("pub static GB2312_TO_UNICODE: [u16; 94 * 94] = [\n");

            for zone in 1..=94 {
                out.push_str("    // Zone ");
                out.push_str(&zone.to_string());
                out.push_str("\n    ");
                for cell in 1..=94 {
                    let b1 = zone + 0xA0;
                    let b2 = cell + 0xA0;
                    let bytes = [b1 as u8, b2 as u8];
                    let (res, _, has_errors) = encoding_rs::GBK.decode(&bytes);
                    let val = if has_errors {
                        0
                    } else {
                        res.chars().next().unwrap_or('\0') as u16
                    };
                    out.push_str(&format!("0x{:04X}, ", val));
                }
                out.push('\n');
            }
            out.push_str("];\n");
            print!("{}", out);
            return Ok(());
        }
        Commands::Compile(args) => {
            let variations = parse_variations(&args.variation)?;
            let mut subset_chars = Vec::new();
            if let Some(ref p) = args.subset {
                subset_chars.extend(parse_subset(p)?);
            }
            if let Some(ref r) = args.ranges {
                subset_chars.extend(parse_ranges(r)?);
            }
            subset_chars.sort();
            subset_chars.dedup();

            let subset = if subset_chars.is_empty() {
                None
            } else {
                Some(subset_chars)
            };

            let ext = args
                .font
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_lowercase());

            let compiled = match ext.as_deref() {
                Some("bdf") => load_bdf(&args.font, &subset, &args.encoding)?,
                Some("ttf") | Some("otf") => {
                    load_ttf(&args.font, args.size, args.threshold, &subset, &variations)?
                }
                _ => {
                    return Err(anyhow!(
                        "Unsupported font format. Must be BDF, TTF, or OTF."
                    ));
                }
            };

            let bytes = serialize_etf(&compiled, args.compress)?;
            let mut outfile = File::create(&args.output).context("Failed to create output file")?;
            outfile.write_all(&bytes)?;

            println!("Compilation successful!");
            inspect_font(&compiled, args.compress)?;
        }
        Commands::Inspect(args) => {
            let variations = parse_variations(&args.variation)?;
            let mut subset_chars = Vec::new();
            if let Some(ref r) = args.ranges {
                subset_chars.extend(parse_ranges(r)?);
            }
            subset_chars.sort();
            subset_chars.dedup();

            let subset = if subset_chars.is_empty() {
                None
            } else {
                Some(subset_chars)
            };

            let ext = args
                .font
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_lowercase());

            let compiled = match ext.as_deref() {
                Some("bdf") => load_bdf(&args.font, &subset, &args.encoding)?,
                Some("ttf") | Some("otf") => {
                    load_ttf(&args.font, args.size, 0.5, &subset, &variations)?
                }
                _ => {
                    return Err(anyhow!(
                        "Unsupported font format. Must be BDF, TTF, or OTF."
                    ));
                }
            };

            inspect_font(&compiled, args.compress)?;
        }
    }

    Ok(())
}

fn parse_subset(path: &PathBuf) -> Result<Vec<char>> {
    let mut file = File::open(path).context("Failed to open subset file")?;
    let mut text = String::new();
    file.read_to_string(&mut text)?;

    let mut chars: Vec<char> = text.chars().filter(|&c| !c.is_control()).collect();
    chars.sort();
    chars.dedup();
    Ok(chars)
}

fn parse_ranges(ranges_str: &str) -> Result<Vec<char>> {
    let mut chars = Vec::new();
    for part in ranges_str.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }

        if part.contains('-') {
            let limits: Vec<&str> = part.split('-').collect();
            if limits.len() != 2 {
                return Err(anyhow!("Invalid range format: {}", part));
            }
            let start = parse_code_point(limits[0])?;
            let end = parse_code_point(limits[1])?;
            if start > end {
                return Err(anyhow!(
                    "Start of range exceeds end: {} - {}",
                    limits[0],
                    limits[1]
                ));
            }
            if end > 0x10FFFF {
                return Err(anyhow!("Code point exceeds Unicode range: {}", limits[1]));
            }
            for cp in start..=end {
                if let Some(ch) = char::from_u32(cp) {
                    chars.push(ch);
                }
            }
        } else {
            let cp = parse_code_point(part)?;
            let ch = char::from_u32(cp)
                .ok_or_else(|| anyhow!("Invalid Unicode scalar value: {}", part))?;
            chars.push(ch);
        }
    }
    chars.sort();
    chars.dedup();
    Ok(chars)
}

fn parse_code_point(s: &str) -> Result<u32> {
    let normalized = s.trim().to_lowercase();
    let without_prefix = normalized.strip_prefix("u+").unwrap_or(normalized.as_str());
    let digits = without_prefix.strip_prefix("0x").unwrap_or(without_prefix);
    u32::from_str_radix(digits, 16).map_err(|_| anyhow!("Invalid code point format: {}", digits))
}

fn parse_variations(values: &[String]) -> Result<Vec<([u8; 4], f32)>> {
    values
        .iter()
        .map(|value| {
            let (tag, value) = value
                .split_once('=')
                .ok_or_else(|| anyhow!("Variation must use TAG=VALUE: {value}"))?;
            let tag: [u8; 4] = tag
                .as_bytes()
                .try_into()
                .map_err(|_| anyhow!("Variation tag must be exactly four ASCII bytes: {tag}"))?;
            if !tag.is_ascii() {
                return Err(anyhow!("Variation tag must be ASCII: {tag:?}"));
            }
            let value = value
                .parse::<f32>()
                .map_err(|_| anyhow!("Invalid variation value: {value}"))?;
            if !value.is_finite() {
                return Err(anyhow!("Variation value must be finite: {value}"));
            }
            Ok((tag, value))
        })
        .collect()
}

fn load_bdf(
    path: &PathBuf,
    subset: &Option<Vec<char>>,
    encoding_label: &str,
) -> Result<CompiledFont> {
    let mut file = File::open(path).context("Failed to open BDF file")?;
    let mut content = String::new();
    file.read_to_string(&mut content)?;

    let mut ascent = 16;
    let mut descent = 0;
    let mut glyphs = Vec::new();

    let mut lines = content.lines().map(|s| s.trim());

    while let Some(line) = lines.next() {
        if line.starts_with("FONT_ASCENT") {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                ascent = parts[1].parse::<u16>()?;
            }
        } else if line.starts_with("FONT_DESCENT") {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                descent = parts[1].parse::<u16>()?;
            }
        } else if line.starts_with("STARTCHAR") {
            let mut enc_val = 0i32;
            let mut dwidth_x = 0;
            let mut width = 0;
            let mut height = 0;
            let mut bbx_x = 0;
            let mut bbx_y = 0;
            let mut bitmap_hex = Vec::new();

            while let Some(gline) = lines.next() {
                if gline.starts_with("ENCODING") {
                    let parts: Vec<&str> = gline.split_whitespace().collect();
                    if parts.len() >= 2 {
                        enc_val = parts[1].parse::<i32>()?;
                    }
                } else if gline.starts_with("DWIDTH") {
                    let parts: Vec<&str> = gline.split_whitespace().collect();
                    if parts.len() >= 2 {
                        dwidth_x = parts[1].parse::<i32>()?;
                    }
                } else if gline.starts_with("BBX") {
                    let parts: Vec<&str> = gline.split_whitespace().collect();
                    if parts.len() >= 5 {
                        width = parts[1].parse::<u32>()?;
                        height = parts[2].parse::<u32>()?;
                        bbx_x = parts[3].parse::<i32>()?;
                        bbx_y = parts[4].parse::<i32>()?;
                    }
                } else if gline.starts_with("BITMAP") {
                    for bline in lines.by_ref() {
                        if bline.starts_with("ENDCHAR") {
                            break;
                        }
                        bitmap_hex.push(bline.to_string());
                    }
                    break;
                }
            }

            let codepoint = if enc_val < 0 {
                0
            } else if encoding_label.to_lowercase() == "utf8" {
                enc_val as u32
            } else {
                let label = encoding_label.as_bytes();
                if let Some(decoder) = encoding_rs::Encoding::for_label(label) {
                    let bytes = if enc_val <= 255 {
                        vec![enc_val as u8]
                    } else {
                        vec![(enc_val >> 8) as u8, (enc_val & 0xFF) as u8]
                    };
                    let (res, _, has_errors) = decoder.decode(&bytes);
                    if has_errors {
                        enc_val as u32
                    } else {
                        res.chars()
                            .next()
                            .map(|c| c as u32)
                            .unwrap_or(enc_val as u32)
                    }
                } else {
                    return Err(anyhow!(
                        "Unsupported BDF encoding label: {}",
                        encoding_label
                    ));
                }
            };

            let mut bitmap_data = Vec::new();
            let row_bytes = (width as usize).div_ceil(8);
            for hex_line in bitmap_hex {
                let clean_line: String =
                    hex_line.chars().filter(|c| c.is_ascii_hexdigit()).collect();
                let mut bytes = Vec::new();
                let mut i = 0;
                while i < clean_line.len() {
                    let end = std::cmp::min(i + 2, clean_line.len());
                    let mut s = clean_line[i..end].to_string();
                    if s.len() == 1 {
                        s.push('0');
                    }
                    if let Ok(b) = u8::from_str_radix(&s, 16) {
                        bytes.push(b);
                    }
                    i += 2;
                }
                while bytes.len() < row_bytes {
                    bytes.push(0);
                }
                bytes.truncate(row_bytes);
                bitmap_data.extend_from_slice(&bytes);
            }

            let bearing_y = (bbx_y + height as i32) as i16;

            glyphs.push(RawGlyph {
                code_point: codepoint,
                width: width as u16,
                height: height as u16,
                bearing_x: bbx_x as i16,
                bearing_y,
                advance_x: dwidth_x as i16,
                bitmap_data,
            });
        }
    }

    if let Some(sub) = subset {
        glyphs.retain(|g| {
            if let Some(ch) = char::from_u32(g.code_point) {
                sub.contains(&ch)
            } else {
                false
            }
        });
    }

    glyphs.sort_by_key(|g| g.code_point);

    Ok(CompiledFont {
        ascent,
        descent,
        line_gap: 0,
        glyphs,
    })
}

fn load_ttf(
    path: &PathBuf,
    size: u16,
    threshold: f32,
    subset: &Option<Vec<char>>,
    variations: &[([u8; 4], f32)],
) -> Result<CompiledFont> {
    let mut file = File::open(path).context("Failed to open font file")?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;

    let mut font =
        FontRef::try_from_slice(&bytes).map_err(|e| anyhow!("Failed to parse TTF: {:?}", e))?;
    for (tag, value) in variations {
        if !font.set_variation(tag, *value) {
            let tag = core::str::from_utf8(tag).unwrap_or("????");
            return Err(anyhow!("Font does not support variation axis: {tag}"));
        }
    }
    let scale = PxScale::from(size as f32);
    let scaled_font = font.as_scaled(scale);

    let ascent = scaled_font.ascent();
    let descent = scaled_font.descent();
    let line_gap = scaled_font.line_gap();

    let chars = if let Some(sub) = subset {
        sub.clone()
    } else {
        (32..127).map(|v| char::from_u32(v).unwrap()).collect()
    };

    let mut glyphs = Vec::new();

    for ch in chars {
        let codepoint = ch as u32;
        let glyph_id = font.glyph_id(ch);
        if glyph_id.0 == 0 {
            continue;
        }

        let outline =
            font.outline_glyph(glyph_id.with_scale_and_position(scale, ab_glyph::point(0.0, 0.0)));

        if let Some(outline) = outline {
            let bounds = outline.px_bounds();
            let width = bounds.width().ceil() as u16;
            let height = bounds.height().ceil() as u16;
            let bearing_x = bounds.min.x.round() as i16;
            let bearing_y = (-bounds.min.y).round() as i16;
            let advance_x = scaled_font.h_advance(glyph_id).round() as i16;

            let row_bytes = (width as usize).div_ceil(8);
            let mut bitmap_data = vec![0u8; row_bytes * height as usize];

            outline.draw(|x, y, coverage| {
                if coverage >= threshold && x < width as u32 && y < height as u32 {
                    let byte_idx = y as usize * row_bytes + x as usize / 8;
                    let bit_idx = 7 - (x % 8);
                    bitmap_data[byte_idx] |= 1 << bit_idx;
                }
            });

            glyphs.push(RawGlyph {
                code_point: codepoint,
                width,
                height,
                bearing_x,
                bearing_y,
                advance_x,
                bitmap_data,
            });
        } else {
            let advance_x = scaled_font.h_advance(glyph_id).round() as i16;
            glyphs.push(RawGlyph {
                code_point: codepoint,
                width: 0,
                height: 0,
                bearing_x: 0,
                bearing_y: 0,
                advance_x,
                bitmap_data: Vec::new(),
            });
        }
    }

    glyphs.sort_by_key(|g| g.code_point);

    Ok(CompiledFont {
        ascent: ascent.round() as u16,
        descent: (-descent).round() as u16,
        line_gap: line_gap.round() as u16,
        glyphs,
    })
}

fn serialize_etf(font: &CompiledFont, compress: bool) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let num_glyphs = font.glyphs.len() as u32;

    let mut fallback_idx = u32::MAX;
    for (idx, glyph) in font.glyphs.iter().enumerate() {
        if glyph.code_point == 0xFFFD {
            fallback_idx = idx as u32;
            break;
        }
    }
    if fallback_idx == u32::MAX {
        for (idx, glyph) in font.glyphs.iter().enumerate() {
            if glyph.code_point == 0x3F {
                fallback_idx = idx as u32;
                break;
            }
        }
    }

    let index_table_offset = 38;
    let glyph_table_offset = index_table_offset + num_glyphs * 8;
    let bitmap_table_offset = glyph_table_offset + num_glyphs * 20;

    out.write_all(b"ETF\x00")?;
    out.write_all(&1u16.to_le_bytes())?; // version
    out.write_all(&38u16.to_le_bytes())?; // header_size
    out.write_all(&0u16.to_le_bytes())?; // flags
    out.write_all(&num_glyphs.to_le_bytes())?;
    out.write_all(&font.ascent.to_le_bytes())?;
    out.write_all(&font.descent.to_le_bytes())?;
    out.write_all(&font.line_gap.to_le_bytes())?;
    out.write_all(&0u16.to_le_bytes())?; // reserved
    out.write_all(&fallback_idx.to_le_bytes())?;
    out.write_all(&index_table_offset.to_le_bytes())?;
    out.write_all(&glyph_table_offset.to_le_bytes())?;
    out.write_all(&bitmap_table_offset.to_le_bytes())?;

    let mut processed_bitmaps = Vec::new();
    for glyph in &font.glyphs {
        let (format, bytes) = if compress {
            (1u16, compress_packbits(&glyph.bitmap_data))
        } else {
            (0u16, glyph.bitmap_data.clone())
        };
        processed_bitmaps.push((format, bytes));
    }

    for (idx, glyph) in font.glyphs.iter().enumerate() {
        out.write_all(&glyph.code_point.to_le_bytes())?;
        out.write_all(&(idx as u32).to_le_bytes())?;
    }

    let mut bitmap_data = Vec::new();
    let mut current_offset = 0u32;

    for (idx, glyph) in font.glyphs.iter().enumerate() {
        let (format, ref bytes) = processed_bitmaps[idx];
        let bitmap_len = bytes.len() as u32;

        out.write_all(&glyph.width.to_le_bytes())?;
        out.write_all(&glyph.height.to_le_bytes())?;
        out.write_all(&glyph.bearing_x.to_le_bytes())?;
        out.write_all(&glyph.bearing_y.to_le_bytes())?;
        out.write_all(&glyph.advance_x.to_le_bytes())?;
        out.write_all(&format.to_le_bytes())?;
        out.write_all(&current_offset.to_le_bytes())?;
        out.write_all(&bitmap_len.to_le_bytes())?;

        bitmap_data.write_all(bytes)?;
        current_offset += bitmap_len;
    }

    out.write_all(&bitmap_data)?;

    Ok(out)
}

fn inspect_font(font: &CompiledFont, compress: bool) -> Result<()> {
    println!("=== ETF Font Inspection ===");
    println!("Total Glyph Count: {}", font.glyphs.len());
    println!("Ascent:            {}", font.ascent);
    println!("Descent:           {}", font.descent);
    println!(
        "Line Height:       {}",
        font.ascent + font.descent + font.line_gap
    );

    println!("Unicode Ranges Covered:");
    if font.glyphs.is_empty() {
        println!("  (none)");
    } else {
        let mut start = font.glyphs[0].code_point;
        let mut prev = start;
        for g in &font.glyphs[1..] {
            if g.code_point == prev + 1 {
                prev = g.code_point;
            } else {
                print_range(start, prev);
                start = g.code_point;
                prev = start;
            }
        }
        print_range(start, prev);
    }

    let num_glyphs = font.glyphs.len() as u32;
    let header_size = 38;
    let index_size = num_glyphs * 8;
    let glyph_table_size = num_glyphs * 20;
    let bitmap_size: usize = font
        .glyphs
        .iter()
        .map(|g| {
            if compress {
                compress_packbits(&g.bitmap_data).len()
            } else {
                g.bitmap_data.len()
            }
        })
        .sum();
    let total_size = header_size + index_size as usize + glyph_table_size as usize + bitmap_size;

    println!("Estimated Flash Footprint:");
    println!("  Header size:         {} bytes", header_size);
    println!("  Index table size:    {} bytes", index_size);
    println!("  Glyph table size:    {} bytes", glyph_table_size);
    println!(
        "  Bitmap data size:    {} bytes{}",
        bitmap_size,
        if compress { " (RLE PackBits)" } else { "" }
    );
    println!("  ------------------------------");
    println!("  Total estimated size: {} bytes", total_size);

    Ok(())
}

fn print_range(start: u32, end: u32) {
    if start == end {
        if let Some(c) = char::from_u32(start) {
            println!("  U+{:04X} ({})", start, c);
        } else {
            println!("  U+{:04X}", start);
        }
    } else {
        println!("  U+{:04X} .. U+{:04X}", start, end);
    }
}

pub fn compress_packbits(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;

    while i < data.len() {
        let mut run_len = 1;
        while i + run_len < data.len() && run_len < 128 && data[i + run_len] == data[i] {
            run_len += 1;
        }

        if run_len > 1 {
            let cmd = (257 - run_len) as u8;
            out.push(cmd);
            out.push(data[i]);
            i += run_len;
        } else {
            let mut lit_len = 1;
            while i + lit_len < data.len() && lit_len < 128 {
                if i + lit_len + 1 < data.len() && data[i + lit_len] == data[i + lit_len + 1] {
                    break;
                }
                lit_len += 1;
            }
            let cmd = (lit_len - 1) as u8;
            out.push(cmd);
            out.extend_from_slice(&data[i..i + lit_len]);
            i += lit_len;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_text_font_core::{BitmapView, FontMap, GlyphProvider};

    #[test]
    fn test_compress_packbits() {
        let input = [0xAA, 0xAA, 0xAA, 0x00, 0x11, 0x11];
        let comp = compress_packbits(&input);
        let mut decomp = vec![0u8; 6];
        embedded_text_font_core::decompress_packbits_row(&comp, 0, 6, &mut decomp);
        assert_eq!(decomp, input);
    }

    #[test]
    fn test_parse_code_point() {
        assert_eq!(parse_code_point("0041").unwrap(), 0x41);
        assert_eq!(parse_code_point("U+4E00").unwrap(), 0x4E00);
        assert_eq!(parse_code_point("0x20").unwrap(), 0x20);
        assert!(parse_code_point("invalid").is_err());
    }

    #[test]
    fn test_parse_ranges() {
        // Contiguous range
        let chars = parse_ranges("0041-0043").unwrap();
        assert_eq!(chars, vec!['A', 'B', 'C']);

        // Individual code point
        let chars = parse_ranges("0020").unwrap();
        assert_eq!(chars, vec![' ']);

        // Comma-separated list with mixed formats
        let chars = parse_ranges("U+0041,0x20,0042-0043").unwrap();
        assert_eq!(chars, vec![' ', 'A', 'B', 'C']); // sorted and deduped

        assert!(parse_ranges("110000").is_err());
        assert!(parse_ranges("0000-110000").is_err());
        assert!(parse_ranges("D800").is_err());
    }

    #[test]
    fn test_parse_variations() {
        assert_eq!(
            parse_variations(&["wght=400".into(), "wdth=87.5".into()]).unwrap(),
            vec![(*b"wght", 400.0), (*b"wdth", 87.5)]
        );
        assert!(parse_variations(&["weight=400".into()]).is_err());
        assert!(parse_variations(&["wght=thin".into()]).is_err());
        assert!(parse_variations(&["wght=NaN".into()]).is_err());
    }

    #[test]
    fn serialized_fonts_round_trip_through_runtime_parser() {
        let compiled = CompiledFont {
            ascent: 1,
            descent: 1,
            line_gap: 0,
            glyphs: vec![RawGlyph {
                code_point: 'A' as u32,
                width: 8,
                height: 2,
                bearing_x: 0,
                bearing_y: 1,
                advance_x: 8,
                bitmap_data: vec![0xAA, 0x55],
            }],
        };

        for compress in [false, true] {
            let bytes = serialize_etf(&compiled, compress).unwrap();
            let font = embedded_text_font::EtfFont::parse(&bytes).unwrap();
            let id = font.lookup('A').unwrap();
            let glyph = font.glyph(id).unwrap();

            assert_eq!(glyph.bitmap.row(0).unwrap().as_slice(), &[0xAA]);
            assert_eq!(glyph.bitmap.row(1).unwrap().as_slice(), &[0x55]);
        }
    }
}
