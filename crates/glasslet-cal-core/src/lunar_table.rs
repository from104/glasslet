//! Packed Korean lunar calendar table, lunar years 1900–2050.
//!
//! Source: the Python package `korean_lunar_calendar` 0.4.0 (table
//! `KOREAN_LUNAR_DATA`, years 1000–2050), which follows the Korea Astronomy
//! and Space Science Institute (KASI). MIT License:
//!
//! > Copyright (c) 2018-2026 Jinil Lee <usingsky@gmail.com>
//! >
//! > Permission is hereby granted, free of charge, to any person obtaining a copy
//! > of this software and associated documentation files (the "Software"), to deal
//! > in the Software without restriction, including without limitation the rights
//! > to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
//! > copies of the Software, and to permit persons to whom the Software is
//! > furnished to do so, subject to the following conditions:
//! >
//! > The above copyright notice and this permission notice shall be included in all
//! > copies or substantial portions of the Software.
//! >
//! > THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
//! > IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
//! > FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
//! > AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
//! > LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
//! > OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
//! > SOFTWARE.
//!
//! Generator: a Python script read the source file as text, took the hex
//! literals of `KOREAN_LUNAR_DATA` for 1900–2050 and repacked each year from
//! the source layout (bits 0–11 month 12…1 is 30 days, 12–15 leap month,
//! 16 leap month is 30 days, 17–25 days in the year) into the layout below.
//! The new-year dates were chained from one anchor (lunar 1900-01-01 =
//! solar 1900-01-31) by adding each year's day count, and the result was
//! checked against the source's own converter for every day from 1900-01-31
//! to 2050-12-31 (0 mismatches).
//!
//! Layout of each `u32`:
//! - bits 0–12: month lengths in calendar order, the leap month in its place
//!   right after the normal month of the same number (bit set = 30 days,
//!   clear = 29); 12 months, or 13 in a leap year.
//! - bits 13–16: the leap month number (0 = none).
//! - bits 17–22: lunar new year as a day offset from solar January 1.

pub(crate) const FIRST_YEAR: i32 = 1900;

/// The table as a constant, for compile-time derived tables.
pub(crate) const DATA: [u32; 151] = [
    0x003d_16d2,
    0x0062_0752,
    0x004c_0ea5,
    0x0038_b64a,
    0x005c_064b,
    0x0044_0a9b,
    0x0030_9556,
    0x0056_056a,
    0x0040_0b59,
    0x002a_5752,
    0x0050_0752,
    0x003a_db25,
    0x0060_0b25,
    0x0048_0a4b,
    0x0032_b29b,
    0x0058_0aad,
    0x0044_056a,
    0x002c_4b69,
    0x0052_0ba9,
    0x003e_fb52,
    0x0064_0d92,
    0x004c_0d25,
    0x0036_ba4d,
    0x005c_0956,
    0x0046_02b5,
    0x002e_95ad,
    0x0056_06d4,
    0x0040_0da9,
    0x002c_5d92,
    0x0050_0e92,
    0x003a_cd26,
    0x005e_0527,
    0x0048_0a57,
    0x0032_b2b6,
    0x0058_0ada,
    0x0044_06d4,
    0x002e_6ea9,
    0x0052_0749,
    0x003c_f693,
    0x0062_0a93,
    0x004c_052b,
    0x0034_ca5b,
    0x005a_096d,
    0x0046_0b6a,
    0x0032_9b54,
    0x0056_0ba4,
    0x0040_0b49,
    0x002a_5a93,
    0x0050_0a95,
    0x0038_f52b,
    0x005e_052d,
    0x0048_0aad,
    0x0034_b56a,
    0x0058_0db2,
    0x0044_0da4,
    0x002e_7d49,
    0x0054_0d4a,
    0x003d_1a95,
    0x0062_0a96,
    0x004c_0556,
    0x0036_cab5,
    0x005a_0ad5,
    0x0046_06d2,
    0x0030_8ea5,
    0x0056_0ea5,
    0x0040_0e4a,
    0x002a_6c96,
    0x004e_0a9b,
    0x003a_f556,
    0x005e_056a,
    0x0048_0b59,
    0x0034_b752,
    0x005a_0752,
    0x0042_0725,
    0x002c_964b,
    0x0052_0a4b,
    0x003d_12ab,
    0x0060_02ad,
    0x004a_056b,
    0x0036_cb69,
    0x005c_0da9,
    0x0046_0d92,
    0x0030_9b25,
    0x0056_0d25,
    0x0041_5a4d,
    0x0064_0a56,
    0x004e_02b6,
    0x0038_d5ad,
    0x0060_06d4,
    0x0048_0da9,
    0x0034_bd92,
    0x005a_0e92,
    0x0044_0d26,
    0x002c_6a56,
    0x0050_0a57,
    0x003d_12b6,
    0x0062_0b5a,
    0x004c_06d4,
    0x0036_aec9,
    0x005c_0749,
    0x0046_0693,
    0x002e_9527,
    0x0054_052b,
    0x003e_0a5b,
    0x002a_555a,
    0x004e_036a,
    0x0038_fb55,
    0x0060_0ba4,
    0x004a_0b49,
    0x0032_ba93,
    0x0058_0a95,
    0x0042_052d,
    0x002c_6a5d,
    0x0050_0aad,
    0x003d_35aa,
    0x0062_05d2,
    0x004c_0da5,
    0x0036_bd4a,
    0x005c_0d4a,
    0x0046_0a95,
    0x0030_952d,
    0x0054_0556,
    0x003e_0ab5,
    0x002a_55aa,
    0x0050_06d2,
    0x0038_cea5,
    0x005e_0ea5,
    0x004a_0e4a,
    0x0034_ac96,
    0x0056_0c9b,
    0x0042_055a,
    0x002c_6ad5,
    0x0052_0b69,
    0x003d_7752,
    0x0062_0752,
    0x004c_0b25,
    0x0036_d64b,
    0x005a_0a4b,
    0x0044_04ab,
    0x002e_a55b,
    0x0054_056d,
    0x003e_0b69,
    0x002a_5b52,
    0x0050_0d92,
    0x003a_fd25,
    0x005e_0d25,
    0x0048_0a4d,
    0x0032_b4ad,
    0x0058_02b6,
    0x0040_05b5,
    0x002c_6da9,
];

/// The table in one place in the binary.
pub(crate) static TABLE: [u32; 151] = DATA;
