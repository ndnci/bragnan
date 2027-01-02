//! The day a picture was taken (ADR-0304): what the camera wrote in it, otherwise the day in its name. A job reads each picture
//! once, and "On this day" shows those of earlier years.

use std::io::Cursor;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Tx, db_err, sqlx, tries};
use exif::{In, Reader, Tag, Value};
use futures_util::StreamExt;
use serde::Serialize;
use sqlx::PgPool;
use time::{Date, Duration, Month, OffsetDateTime};
use uuid::Uuid;

use crate::{FILE_COLUMNS, File, Stores};

/// Pictures read one after the other before others are looked for.
const AT_ONCE: i64 = 50;
/// The camera writes the day at the beginning of a picture: the rest is never read.
const BEGINNING: u64 = 1024 * 1024;
/// Before it, no camera wrote a day: it is the one of a clock that was never set.
const FIRST_YEAR: i32 = 1990;
/// What is younger is no memory yet: around a New Year, the days of the year before are only last week.
const YOUNGEST_DAYS: i32 = 180;
/// Pictures of one day at most, and how many days around it are looked at when it has none.
const MOST: i64 = 60;
const AROUND: i64 = 3;

fn date(year: i32, month: u8, day: u8) -> Option<Date> {
    let day = Date::from_calendar_date(year, Month::try_from(month).ok()?, day).ok()?;
    let latest = OffsetDateTime::now_utc().date() + Duration::days(1);
    (year >= FIRST_YEAR && day <= latest).then_some(day)
}

/// What the camera wrote. Nothing for a picture without it, or whose beginning says nothing that can be read.
fn written(beginning: &[u8]) -> Option<Date> {
    let read = Reader::new()
        .continue_on_error(true)
        .read_from_container(&mut Cursor::new(beginning))
        .or_else(|e| e.distill_partial_result(|_| {}))
        .ok()?;
    [Tag::DateTimeOriginal, Tag::DateTimeDigitized]
        .into_iter()
        .find_map(|tag| {
            let Value::Ascii(said) = &read.get_field(tag, In::PRIMARY)?.value else {
                return None;
            };
            let at = exif::DateTime::from_ascii(said.first()?).ok()?;
            date(i32::from(at.year), at.month, at.day)
        })
}

/// The day in the name that a phone or a messaging app gives: `IMG_20240131_1012.jpg`, `PXL_20240131…`, `IMG-20240131-WA0007`,
/// `2024-01-31 10.12.03.jpg`. That of a picture of a screen is not the day of a memory.
fn named(name: &str) -> Option<Date> {
    let low = name.to_lowercase();
    if ["screenshot", "screen shot", "screen_shot", "screen-shot"]
        .iter()
        .any(|s| low.contains(s))
    {
        return None;
    }
    let bytes = low.as_bytes();
    let digit = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_digit);
    let number = |from: usize, to: usize| {
        bytes[from..to]
            .iter()
            .fold(0_i32, |n, b| n * 10 + i32::from(b - b'0'))
    };
    (0..bytes.len()).find_map(|i| {
        if i > 0 && digit(i - 1) || !(i..i + 4).all(digit) {
            return None;
        }
        // Together, or with the same sign between the three.
        let (month, day) = match bytes.get(i + 4)? {
            b'0'..=b'9' => (i + 4, i + 6),
            sign @ (b'-' | b'_' | b'.') if bytes.get(i + 7) == Some(sign) => (i + 5, i + 8),
            _ => return None,
        };
        if !(month..month + 2).chain(day..day + 2).all(digit) || digit(day + 2) {
            return None;
        }
        date(
            number(i, i + 4),
            number(month, month + 2) as u8,
            number(day, day + 2) as u8,
        )
    })
}

/// Reads the day of the pictures nobody looked at yet, for as long as `until` says. One that cannot be read is tried again
/// later, a few times, then left with the day of its name.
pub async fn read_new(pool: &PgPool, stores: &Stores, mut until: impl FnMut() -> bool) -> Result<u64, Error> {
    let mut done = 0;
    let mut after = Uuid::nil();
    while until() {
        let new: Vec<(Uuid, Uuid, i32, String)> = sqlx::query_as(
            "SELECT v.id, v.file_id, v.version, f.name FROM file_versions v
             JOIN files f ON f.id = v.file_id AND f.current_version = v.version
             WHERE v.taken_read_at IS NULL AND v.mime LIKE 'image/%' AND v.id > $1
               AND f.deleted_at IS NULL AND f.scan_status <> 'infected'
             ORDER BY v.id LIMIT $2",
        )
        .bind(after)
        .bind(AT_ONCE)
        .fetch_all(pool)
        .await
        .map_err(db_err)?;
        let Some(last) = new.last() else { break };
        after = last.0;
        for (id, file, version, name) in new {
            if !until() {
                break;
            }
            let key = format!("file_taken:{id}");
            if !tries::may(pool, &key).await? {
                continue;
            }
            let camera = match beginning(pool, stores, file, version).await {
                Ok(bytes) => tokio::task::spawn_blocking(move || written(&bytes))
                    .await
                    .unwrap_or_default(),
                Err(e) => {
                    if !tries::failed(pool, &key, &e.message, tries::SOON).await? {
                        continue;
                    }
                    None
                }
            };
            // One that was cropped or turned here lost what the camera wrote: it keeps the day of the version before.
            sqlx::query(
                "UPDATE file_versions v SET taken_read_at = now(), taken_on = coalesce($2, $3,
                     (SELECT b.taken_on FROM file_versions b WHERE b.file_id = v.file_id AND b.version < v.version
                        AND b.taken_on IS NOT NULL ORDER BY b.version DESC LIMIT 1))
                 WHERE v.id = $1",
            )
            .bind(id)
            .bind(camera)
            .bind(named(&name))
            .execute(pool)
            .await
            .map_err(db_err)?;
            tries::forget(pool, &key).await?;
            done += 1;
        }
    }
    Ok(done)
}

async fn beginning(pool: &PgPool, stores: &Stores, file: Uuid, version: i32) -> Result<Vec<u8>, Error> {
    let d = crate::download_system(pool, file, Some(version)).await?;
    let size = u64::try_from(d.size).unwrap_or_default();
    if size == 0 {
        return Ok(Vec::new());
    }
    let mut stream = crate::open_range(stores, pool, &d, 0, size.min(BEGINNING) - 1).await?;
    let mut bytes = Vec::new();
    while let Some(part) = stream.next().await {
        let part = part.map_err(|e| Error::new(ErrorKind::Internal, e.to_string()))?;
        bytes.extend_from_slice(&part);
    }
    Ok(bytes)
}

/// A picture, and the day it was taken.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
#[schema(as = PictureMemory)]
pub struct Memory {
    #[sqlx(flatten)]
    pub file: File,
    #[schema(value_type = String, format = Date)]
    #[serde(serialize_with = "as_date")]
    pub taken_on: Date,
}

/// As `2026-01-02`: a date alone is written as its year and its day of the year.
fn as_date<S: serde::Serializer>(day: &Date, to: S) -> Result<S::Ok, S::Error> {
    to.collect_str(day)
}

/// What was taken on one day of earlier years.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = PictureMemories)]
pub struct Memories {
    /// The last year first.
    pub pictures: Vec<Memory>,
    /// Nothing was taken that very day: these are of the days around it.
    pub around: bool,
}

/// The pictures the caller sees that were taken on this day of an earlier year, or around it when there is none.
pub async fn on_this_day(tx: &mut Tx, day: Date) -> Result<Memories, Error> {
    let of = async |tx: &mut Tx, around: i64| -> Result<Vec<Memory>, Error> {
        let days: Vec<i32> = (-around..=around)
            .filter_map(|n| day.checked_add(Duration::days(n)))
            .map(|d| i32::from(u8::from(d.month())) * 100 + i32::from(d.day()))
            .collect();
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {FILE_COLUMNS}, t.taken_on FROM files f
             JOIN file_versions t ON t.file_id = f.id AND t.version = f.current_version
             WHERE taken_day(t.taken_on) = ANY ($1) AND t.taken_on < $2::date - $4
               AND f.deleted_at IS NULL AND f.scan_status <> 'infected' AND f.mime LIKE 'image/%'
             ORDER BY t.taken_on DESC, f.name, f.id LIMIT $3"
        )))
        .bind(days)
        .bind(day)
        .bind(MOST)
        .bind(YOUNGEST_DAYS)
        .fetch_all(&mut **tx)
        .await
        .map_err(db_err)
    };
    let pictures = of(&mut *tx, 0).await?;
    if !pictures.is_empty() {
        return Ok(Memories {
            pictures,
            around: false,
        });
    }
    let pictures = of(&mut *tx, AROUND).await?;
    Ok(Memories {
        around: !pictures.is_empty(),
        pictures,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_day_in_a_name() {
        let day = |name: &str| named(name).map(|d| d.to_string());
        for name in [
            "IMG_20240131_101203.jpg",
            "PXL_20240131_101203123.jpg",
            "IMG-20240131-WA0007.jpg",
            "2024-01-31 10.12.03.jpg",
            "signal-2024-01-31-101203.jpeg",
            "20240131.heic",
        ] {
            assert_eq!(day(name).as_deref(), Some("2024-01-31"), "{name}");
        }
        for name in [
            "Screenshot_20240131-101203.png",
            "IMG_4512.jpg",
            "20241331.jpg",
            "order-202401311.png",
            "2024-01_31.png",
            "29990101.jpg",
            "18990101.jpg",
            "2024",
            "été 2024.jpg",
        ] {
            assert_eq!(day(name), None, "{name}");
        }
    }

    /// The smallest JPEG with what a camera writes: one tag in a directory of its own.
    fn photo(said: &str) -> Vec<u8> {
        let mut tiff = b"II*\0\x08\0\0\0\x01\0\x69\x87\x04\0\x01\0\0\0\x1a\0\0\0\0\0\0\0".to_vec();
        tiff.extend(b"\x01\0\x03\x90\x02\0\x14\0\0\0\x2c\0\0\0\0\0\0\0");
        tiff.extend(said.as_bytes());
        tiff.push(0);
        let mut out = b"\xff\xd8\xff\xe1".to_vec();
        out.extend(((tiff.len() + 8) as u16).to_be_bytes());
        out.extend(b"Exif\0\0");
        out.extend(tiff);
        // The picture itself is cut: only the beginning of a file is read.
        out.extend(b"\xff\xdb\0\x43");
        out
    }

    #[test]
    fn what_the_camera_wrote() {
        let day = |said: &str| written(&photo(said)).map(|d| d.to_string());
        assert_eq!(day("2023:07:14 18:30:00").as_deref(), Some("2023-07-14"));
        assert_eq!(day("    :  :     :  :  "), None);
        assert_eq!(day("1970:01:01 00:00:00"), None);
        assert_eq!(written(b"\x89PNG\r\n\x1a\n"), None);
        assert_eq!(written(b""), None);
    }
}
