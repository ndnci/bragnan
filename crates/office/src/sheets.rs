//! An Excel file from sheets: columns with their formats, rows of values and formulas, a line of totals and
//! a chart. The results of the formulas are written beside them ([`crate::formula`]).

use rust_xlsxwriter::{
    Chart as ExcelChart, ChartLegendPosition, ChartType, DocProperties, ExcelDateTime, Format as CellFormat,
    FormatAlign, FormatBorder, Formula, Workbook, Worksheet, XlsxError,
};
use serde::Deserialize;
use serde_json::Value;

use crate::chart::ChartKind;
use crate::formula::{Book, Got, No, name_of, text};
use crate::look::{Look, Style};
use crate::{About, Refused, from_the_right, refused};

const MOST_SHEETS: usize = 20;
const MOST_COLUMNS: usize = 60;
const MOST_ROWS: usize = 5_000;

/// How the values of a column are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    #[default]
    Text,
    Number,
    /// With the currency of the column.
    Money,
    /// 0.25 is written 25%.
    Percent,
    /// `2026-12-25`.
    Date,
    /// `2026-12-25T18:30`.
    DateTime,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Column {
    pub title: String,
    #[serde(default)]
    pub format: Format,
    /// `€`, `$`, `CHF`.
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub decimals: Option<u8>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SheetChart {
    pub kind: ChartKind,
    #[serde(default)]
    pub title: Option<String>,
    /// The title of the column whose values are along the axis.
    pub labels: String,
    /// The titles of the columns it shows.
    pub values: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Sheet {
    pub name: String,
    pub columns: Vec<Column>,
    /// The cells of each row; a text that starts with `=` is a formula.
    pub rows: Vec<Vec<Value>>,
    /// The word at the start of a last line that adds up numbers and amounts.
    #[serde(default)]
    pub total: Option<String>,
    #[serde(default)]
    pub chart: Option<SheetChart>,
}

impl Column {
    fn pattern(&self) -> String {
        let decimals = |by_default: u8| {
            let d = usize::from(self.decimals.unwrap_or(by_default).min(8));
            if d == 0 {
                String::new()
            } else {
                format!(".{}", "0".repeat(d))
            }
        };
        match self.format {
            Format::Text => "General".into(),
            Format::Number => format!("#,##0{}", decimals(0)),
            Format::Money => {
                let n = format!("#,##0{}", decimals(2));
                match self.currency.as_deref().map(|c| c.trim().replace('"', "")) {
                    Some(c) if ["$", "£", "¥", "US$", "R$"].contains(&c.as_str()) => format!("\"{c}\"{n}"),
                    Some(c) if !c.is_empty() => format!("{n}\"\u{a0}{c}\""),
                    _ => n,
                }
            }
            Format::Percent => format!("0{}%", decimals(0)),
            Format::Date => "yyyy-mm-dd".into(),
            Format::DateTime => "yyyy-mm-dd hh:mm".into(),
        }
    }

    fn counts(&self) -> bool {
        matches!(self.format, Format::Number | Format::Money)
    }

    fn is_text(&self) -> bool {
        self.format == Format::Text
    }
}

impl Sheet {
    fn check(&self, others: &[Sheet]) -> Result<(), Refused> {
        let name = &self.name;
        if name.trim().is_empty()
            || name.chars().count() > 31
            || name.contains(['[', ']', ':', '*', '?', '/', '\\'])
        {
            return refused(format!(
                "“{name}” cannot be the name of a sheet: 1 to 31 characters, without [ ] : * ? / \\."
            ));
        }
        if others
            .iter()
            .filter(|s| s.name.eq_ignore_ascii_case(name))
            .count()
            > 1
        {
            return refused(format!("Two sheets are named “{name}”."));
        }
        if self.columns.is_empty() || self.columns.len() > MOST_COLUMNS || self.rows.len() > MOST_ROWS {
            return refused(format!(
                "The sheet “{name}” needs 1 to {MOST_COLUMNS} columns, and {MOST_ROWS} rows at most."
            ));
        }
        if let Some((i, r)) = self
            .rows
            .iter()
            .enumerate()
            .find(|(_, r)| r.len() > self.columns.len())
        {
            return refused(format!(
                "Sheet “{name}”, row {}: {} cells for {} columns.",
                i + 2,
                r.len(),
                self.columns.len()
            ));
        }
        if let Some((i, _)) = self
            .rows
            .iter()
            .enumerate()
            .find(|(_, r)| r.iter().any(|c| c.is_object() || c.is_array()))
        {
            return refused(format!(
                "Sheet “{name}”, row {}: a cell is a text, a number, true, false or null.",
                i + 2
            ));
        }
        Ok(())
    }

    /// The last line, that adds up the columns of numbers.
    fn totals(&self) -> Option<Vec<Value>> {
        let word = self.total.as_deref().map(str::trim).filter(|w| !w.is_empty())?;
        if self.rows.is_empty() || !self.columns.iter().any(Column::counts) {
            return None;
        }
        let last = self.rows.len() as u32;
        let mut line: Vec<Value> = self
            .columns
            .iter()
            .enumerate()
            .map(|(i, c)| {
                if c.counts() {
                    Value::String(format!(
                        "=SUM({}:{})",
                        name_of(1, i as u32),
                        name_of(last, i as u32)
                    ))
                } else {
                    Value::Null
                }
            })
            .collect();
        if line[0].is_null() {
            line[0] = Value::String(word.to_owned());
        }
        Some(line)
    }

    /// Every cell, its head and its totals included.
    fn grid(&self) -> Vec<Vec<Value>> {
        let head = self
            .columns
            .iter()
            .map(|c| Value::String(c.title.clone()))
            .collect();
        std::iter::once(head)
            .chain(self.rows.iter().cloned())
            .chain(self.totals())
            .collect()
    }
}

/// The columns, with as many decimals as their values have where nobody said how many: Excel leaves a lone
/// separator after a whole number otherwise.
fn with_decimals(of: &Sheet, n: usize, grid: &[Vec<Value>], book: &mut Book<'_>) -> Vec<Column> {
    let mut out = of.columns.clone();
    for (i, c) in out.iter_mut().enumerate() {
        if c.decimals.is_some() || !matches!(c.format, Format::Number | Format::Percent) {
            continue;
        }
        let mut most = 0;
        for (r, row) in grid.iter().enumerate().skip(1) {
            let formula = row
                .get(i)
                .and_then(Value::as_str)
                .is_some_and(|s| s.starts_with('='));
            let Ok(Got::Number(x)) = book.cell(n, r as u32, i as u32) else {
                continue;
            };
            let x = if c.format == Format::Percent { x * 100.0 } else { x };
            let digits = text(&Got::Number(x)).split_once('.').map_or(0, |(_, d)| d.len());
            let limit = match (c.format, formula) {
                (Format::Percent, _) => 1,
                (_, true) => 2,
                _ => 4,
            };
            most = most.max(digits.min(limit));
        }
        c.decimals = Some(most as u8);
    }
    out
}

/// A day, or a moment, as Excel counts them.
fn day(text: &str) -> Option<ExcelDateTime> {
    let t = text.trim().trim_end_matches('Z');
    let shaped = t.len() >= 10 && t.as_bytes()[4] == b'-' && t.as_bytes()[7] == b'-';
    shaped.then(|| ExcelDateTime::parse_from_str(t).ok()).flatten()
}

fn broken(e: XlsxError) -> Refused {
    Refused(format!("The file could not be written: {e}."))
}

struct Formats {
    text: CellFormat,
    /// Of each column.
    values: Vec<CellFormat>,
    totals: Vec<CellFormat>,
    head: CellFormat,
    head_right: CellFormat,
}

impl Formats {
    fn new(columns: &[Column], style: &Style) -> Self {
        let line = |f: CellFormat| {
            f.set_border_bottom(FormatBorder::Hair)
                .set_border_bottom_color(style.line)
        };
        let base = || {
            CellFormat::new()
                .set_font_color(style.ink)
                .set_align(FormatAlign::Top)
        };
        let head = CellFormat::new()
            .set_bold()
            .set_font_color("FFFFFF")
            .set_background_color(style.accents[0])
            .set_align(FormatAlign::VerticalCenter)
            .set_text_wrap();
        let values: Vec<CellFormat> = columns
            .iter()
            .map(|c| match c.format {
                Format::Text => line(base().set_text_wrap()),
                Format::Date | Format::DateTime => {
                    line(base().set_num_format(c.pattern()).set_align(FormatAlign::Left))
                }
                _ => line(base().set_num_format(c.pattern())),
            })
            .collect();
        let totals = values
            .iter()
            .map(|f| {
                f.clone()
                    .set_bold()
                    .set_background_color(style.soft)
                    .set_border_top(FormatBorder::Thin)
                    .set_border_top_color(style.accents[0])
            })
            .collect();
        Self {
            text: line(base().set_text_wrap()),
            values,
            totals,
            head_right: head.clone().set_align(FormatAlign::Right),
            head,
        }
    }
}

/// Writes one value; gives how many characters it shows, for the width of its column.
fn put(
    sheet: &mut Worksheet,
    (row, column): (u32, u16),
    value: &Value,
    of: &Column,
    (format, plain): (&CellFormat, &CellFormat),
    got: Option<&Got>,
) -> Result<usize, XlsxError> {
    let shown = |n: f64| {
        let whole = format!("{:.0}", n.abs()).len();
        let decimals = usize::from(
            of.decimals
                .unwrap_or(if of.format == Format::Money { 2 } else { 0 }),
        );
        whole + whole / 3 + decimals + 3 + of.currency.as_deref().map_or(0, |c| c.chars().count() + 1)
    };
    Ok(match value {
        Value::Null => {
            sheet.write_blank(row, column, format)?;
            0
        }
        Value::Bool(b) => {
            sheet.write_boolean_with_format(row, column, *b, plain)?;
            5
        }
        Value::Number(n) => {
            let n = n.as_f64().unwrap_or_default();
            sheet.write_number_with_format(row, column, n, format)?;
            shown(n)
        }
        Value::String(s) if s.starts_with('=') => {
            let result = got.map(text).unwrap_or_default();
            let wide = match got {
                Some(Got::Number(n)) => shown(*n),
                _ => result.chars().count(),
            };
            sheet.write_formula_with_format(row, column, Formula::new(s).set_result(result), format)?;
            wide
        }
        Value::String(s) => {
            let date = matches!(of.format, Format::Date | Format::DateTime)
                .then(|| day(s))
                .flatten();
            let number = (!of.is_text() && date.is_none())
                .then(|| s.trim().parse::<f64>().ok())
                .flatten();
            match (date, number.filter(|n| n.is_finite())) {
                (Some(d), _) => {
                    sheet.write_datetime_with_format(row, column, &d, format)?;
                    if of.format == Format::Date { 11 } else { 17 }
                }
                (_, Some(n)) => {
                    sheet.write_number_with_format(row, column, n, format)?;
                    shown(n)
                }
                _ => {
                    sheet.write_string_with_format(
                        row,
                        column,
                        s,
                        if of.is_text() { format } else { plain },
                    )?;
                    s.lines().map(|l| l.chars().count()).max().unwrap_or(0)
                }
            }
        }
        _ => 0,
    })
}

fn chart(of: &Sheet, c: &SheetChart, style: &Style) -> Result<ExcelChart, Refused> {
    let find = |title: &str| {
        of.columns.iter().position(|x| x.title == title).ok_or_else(|| {
            Refused(format!(
                "Sheet “{}”: its chart names the column “{title}”, which is not there.",
                of.name
            ))
        })
    };
    if c.values.is_empty() || (c.kind == ChartKind::Pie && c.values.len() > 1) {
        return refused(format!(
            "Sheet “{}”: its chart shows one column at least, and a pie just one.",
            of.name
        ));
    }
    let labels = find(&c.labels)? as u16;
    let last = of.rows.len() as u32;
    let mut out = ExcelChart::new(match c.kind {
        ChartKind::Columns => ChartType::Column,
        ChartKind::Bars => ChartType::Bar,
        ChartKind::Line => ChartType::Line,
        ChartKind::Pie => ChartType::Pie,
    });
    let name = of.name.as_str();
    for (i, title) in c.values.iter().enumerate() {
        let column = find(title)? as u16;
        let series = out
            .add_series()
            .set_name((name, 0, column))
            .set_categories((name, 1, labels, last, labels))
            .set_values((name, 1, column, last, column));
        let colour = style.accents[i % style.accents.len()];
        match c.kind {
            ChartKind::Columns | ChartKind::Bars => {
                series.set_format(
                    rust_xlsxwriter::ChartFormat::new()
                        .set_solid_fill(rust_xlsxwriter::ChartSolidFill::new().set_color(colour)),
                );
            }
            ChartKind::Line => {
                series.set_format(
                    rust_xlsxwriter::ChartFormat::new()
                        .set_line(rust_xlsxwriter::ChartLine::new().set_color(colour).set_width(2.5)),
                );
            }
            ChartKind::Pie => {}
        }
    }
    match c.title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => {
            out.title().set_name(t);
        }
        None => {
            out.title().set_hidden();
        }
    }
    if c.kind == ChartKind::Pie || c.values.len() > 1 {
        out.legend().set_position(ChartLegendPosition::Bottom);
    } else {
        out.legend().set_hidden();
    }
    if c.kind == ChartKind::Bars {
        out.y_axis().set_reverse();
    }
    if c.kind != ChartKind::Pie {
        // Light, behind what is shown.
        let mut line = rust_xlsxwriter::ChartLine::new();
        line.set_color("#D9DCE3").set_width(0.75);
        match c.kind {
            ChartKind::Bars => out.x_axis().set_major_gridlines_line(&line),
            _ => out.y_axis().set_major_gridlines_line(&line),
        };
    }
    out.set_width(640).set_height(380);
    Ok(out)
}

pub(crate) fn write(sheets: &[Sheet], look: Look, about: &About) -> Result<Vec<u8>, Refused> {
    if sheets.is_empty() || sheets.len() > MOST_SHEETS {
        return refused(format!("A workbook has 1 to {MOST_SHEETS} sheets."));
    }
    for s in sheets {
        s.check(sheets)?;
    }
    let style = look.on_paper();
    let grids: Vec<Vec<Vec<Value>>> = sheets.iter().map(Sheet::grid).collect();
    let mut book = Book::new(
        sheets
            .iter()
            .map(|s| s.name.as_str())
            .zip(grids.iter().cloned())
            .collect(),
    );
    let mut file = Workbook::new();
    file.set_properties(
        &DocProperties::new()
            .set_title(&about.title)
            .set_author(&about.author),
    );
    for (n, (of, grid)) in sheets.iter().zip(&grids).enumerate() {
        let columns = with_decimals(of, n, grid, &mut book);
        let formats = Formats::new(&columns, &style);
        let sheet = file.add_worksheet();
        sheet.set_name(&of.name).map_err(broken)?;
        let last = grid.len() - 1;
        let totals = of.totals().is_some();
        let mut widths: Vec<usize> = Vec::with_capacity(of.columns.len());
        for (i, c) in columns.iter().enumerate() {
            let format = if c.counts() || c.format == Format::Percent {
                &formats.head_right
            } else {
                &formats.head
            };
            sheet
                .write_string_with_format(0, i as u16, &c.title, format)
                .map_err(broken)?;
            // The button of the filter takes some room.
            widths.push(c.title.chars().count().min(24) + 3);
        }
        for (r, row) in grid.iter().enumerate().skip(1) {
            let total = totals && r == last;
            for (i, column) in columns.iter().enumerate() {
                let value = row.get(i).unwrap_or(&Value::Null);
                let formula = value.as_str().is_some_and(|s| s.starts_with('='));
                let got = if formula {
                    match book.cell(n, r as u32, i as u32) {
                        Ok(got) => Some(got),
                        Err(No::Unknown) => None,
                        Err(No::Error(e)) => {
                            return refused(format!(
                                "Sheet “{}”, cell {}: the formula gives {e}. Correct it, or put IFERROR around it.",
                                of.name,
                                name_of(r as u32, i as u32)
                            ));
                        }
                        Err(No::Wrong(why)) => {
                            return refused(format!(
                                "Sheet “{}”, cell {}: the formula cannot be written, {why}.",
                                of.name,
                                name_of(r as u32, i as u32)
                            ));
                        }
                    }
                } else {
                    None
                };
                let format = if total {
                    &formats.totals[i]
                } else {
                    &formats.values[i]
                };
                let plain = if total { &formats.totals[i] } else { &formats.text };
                let wide = put(
                    sheet,
                    (r as u32, i as u16),
                    value,
                    column,
                    (format, plain),
                    got.as_ref(),
                )
                .map_err(broken)?;
                widths[i] = widths[i].max(wide + 2);
            }
        }
        for (i, w) in widths.iter().enumerate() {
            sheet
                .set_column_width(i as u16, (*w).clamp(9, 48) as f64)
                .map_err(broken)?;
        }
        let across = of.columns.len() as u16 - 1;
        sheet.set_row_height(0, 24).map_err(broken)?;
        sheet.set_freeze_panes(1, 0).map_err(broken)?;
        if !of.rows.is_empty() {
            // The totals are not one of the rows that are sorted and filtered.
            sheet
                .autofilter(0, 0, of.rows.len() as u32, across)
                .map_err(broken)?;
        }
        sheet.set_repeat_rows(0, 0).map_err(broken)?;
        sheet.set_print_fit_to_pages(1, 0);
        if of.columns.len() > 6 {
            sheet.set_landscape();
        }
        if from_the_right(&of.columns.iter().map(|c| c.title.as_str()).collect::<String>()) {
            sheet.set_right_to_left(true);
        }
        if let Some(c) = of.chart.as_ref().filter(|_| !of.rows.is_empty()) {
            let drawn = chart(of, c, &style)?;
            sheet
                .insert_chart_with_offset(1, across + 2, &drawn, 0, 0)
                .map_err(broken)?;
        }
    }
    file.save_to_buffer().map_err(broken)
}
