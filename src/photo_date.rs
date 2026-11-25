//! Calendar dates for the photo stream. Keep the camera's recorded day intact.
use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::Path,
};

use exif::{Exif, In, Tag, Value};
use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time};

pub(crate) fn read_taken_at(path: &Path) -> Option<i64> {
    let mut input = BufReader::new(File::open(path).ok()?);
    let mut reader = exif::Reader::new();
    reader.continue_on_error(true);
    let exif = reader
        .read_from_container(&mut input)
        .or_else(|error| error.distill_partial_result(|_| {}))
        .ok()?;
    taken_at(&exif)
}

pub(crate) fn from_exif(mut data: Vec<u8>) -> Option<i64> {
    if data.starts_with(b"Exif\0\0") {
        data.drain(..6);
    }
    let mut reader = exif::Reader::new();
    reader.continue_on_error(true);
    let exif = reader
        .read_raw(data)
        .or_else(|error| error.distill_partial_result(|_| {}))
        .ok()?;
    taken_at(&exif)
}

// Some PNGs put EXIF after the image data. Seek over unrelated chunks rather
// than reading every compressed pixel just to find a date (or its absence).
pub(crate) fn read_png_taken_at(path: &Path) -> Option<i64> {
    let file = File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    let mut input = BufReader::new(file);
    let mut signature = [0; 8];
    input.read_exact(&mut signature).ok()?;
    if &signature != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let mut position = 8_u64;
    while position.checked_add(12)? <= length {
        let mut header = [0; 8];
        input.read_exact(&mut header).ok()?;
        let size = u32::from_be_bytes(header[..4].try_into().ok()?);
        let next = position.checked_add(12 + u64::from(size))?;
        if next > length {
            return None;
        }
        match &header[4..] {
            b"eXIf" => {
                if size > 16 * 1024 * 1024 {
                    return None;
                }
                let mut data = vec![0; size as usize];
                input.read_exact(&mut data).ok()?;
                return from_exif(data);
            }
            b"IEND" => return None,
            _ => {
                input.seek(SeekFrom::Start(next)).ok()?;
            }
        }
        position = next;
    }
    None
}

fn taken_at(exif: &Exif) -> Option<i64> {
    for tag in [Tag::DateTimeOriginal, Tag::DateTimeDigitized, Tag::DateTime] {
        let Some(field) = exif.get_field(tag, In::PRIMARY) else {
            continue;
        };
        let Value::Ascii(values) = &field.value else {
            continue;
        };
        let Some(value) = values.first() else {
            continue;
        };
        if let Some(timestamp) = parse_taken_at(value) {
            return Some(timestamp);
        }
    }
    None
}

fn parse_taken_at(value: &[u8]) -> Option<i64> {
    let text = std::str::from_utf8(value).ok()?.trim_matches('\0').trim();
    if text.len() < 19 || !text.is_ascii() {
        return None;
    }
    if &text[4..5] != ":"
        || &text[7..8] != ":"
        || &text[10..11] != " "
        || &text[13..14] != ":"
        || &text[16..17] != ":"
    {
        return None;
    }
    let date = Date::from_calendar_date(
        text[..4].parse().ok()?,
        Month::try_from(text[5..7].parse::<u8>().ok()?).ok()?,
        text[8..10].parse().ok()?,
    )
    .ok()?;
    let time = Time::from_hms(
        text[11..13].parse().ok()?,
        text[14..16].parse().ok()?,
        text[17..19].parse().ok()?,
    )
    .ok()?;
    // This is a calendar ordering key, not a conversion to the viewer's timezone.
    Some(
        PrimitiveDateTime::new(date, time)
            .assume_utc()
            .unix_timestamp()
            * 1000,
    )
}

pub(crate) fn calendar_date(timestamp: i64) -> Option<String> {
    OffsetDateTime::from_unix_timestamp(timestamp.div_euclid(1000))
        .ok()
        .map(|value| value.date().to_string())
}
