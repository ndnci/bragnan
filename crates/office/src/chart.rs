//! A chart of a slide. It is one of PowerPoint, not a picture of one: its numbers are in a workbook inside
//! the file, and people change them there.

use std::fmt::Write as _;

use rust_xlsxwriter::Workbook;
use serde::Deserialize;

use crate::look::Style;
use crate::package::esc;
use crate::{Refused, refused};

const MOST_SERIES: usize = 6;
const MOST_LABELS: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartKind {
    Columns,
    Bars,
    Line,
    Pie,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Series {
    #[serde(default)]
    pub name: String,
    /// One for each label; none where there is no number.
    pub values: Vec<Option<f64>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Chart {
    pub kind: ChartKind,
    pub labels: Vec<String>,
    pub series: Vec<Series>,
    /// Written after each number: `%`, `€`.
    #[serde(default)]
    pub unit: Option<String>,
}

impl Chart {
    pub(crate) fn check(&self) -> Result<(), Refused> {
        if self.labels.is_empty() || self.series.is_empty() {
            return refused("A chart needs labels, and at least one series with its values.");
        }
        if self.labels.len() > MOST_LABELS || self.series.len() > MOST_SERIES {
            return refused(format!(
                "A chart of a slide holds {MOST_LABELS} labels and {MOST_SERIES} series at most: group some of them."
            ));
        }
        if self.kind == ChartKind::Pie && self.series.len() > 1 {
            return refused("A pie shows one series: use columns to compare several.");
        }
        for s in &self.series {
            if s.values.len() != self.labels.len() {
                return refused(format!(
                    "The series “{}” has {} values for {} labels: give one value for each label.",
                    s.name,
                    s.values.len(),
                    self.labels.len()
                ));
            }
            if s.values.iter().flatten().any(|v| !v.is_finite()) {
                return refused("A value of the chart is not a number.");
            }
        }
        Ok(())
    }

    /// How its numbers are written.
    fn format(&self) -> String {
        let decimals = self
            .series
            .iter()
            .flat_map(|s| s.values.iter().flatten())
            .any(|v| v.fract().abs() > 1e-9);
        let number = if decimals { "#,##0.0" } else { "#,##0" };
        match self.unit.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
            Some(u) => format!("{number}\"\u{a0}{}\"", u.replace('"', "")),
            None => number.into(),
        }
    }

    /// The workbook its numbers are kept in.
    pub(crate) fn workbook(&self) -> Result<Vec<u8>, Refused> {
        let mut book = Workbook::new();
        let made = (|| {
            let sheet = book.add_worksheet();
            for (r, label) in self.labels.iter().enumerate() {
                sheet.write_string(r as u32 + 1, 0, label)?;
            }
            for (c, s) in self.series.iter().enumerate() {
                let column = c as u16 + 1;
                sheet.write_string(0, column, &s.name)?;
                for (r, v) in s.values.iter().enumerate() {
                    if let Some(v) = v {
                        sheet.write_number(r as u32 + 1, column, *v)?;
                    }
                }
            }
            book.save_to_buffer()
        })();
        made.map_err(|e| Refused(format!("The numbers of the chart could not be written: {e}.")))
    }

    pub(crate) fn xml(&self, style: &Style, language: &str) -> String {
        let format = esc(&self.format());
        let last = self.labels.len() + 1;
        let fill = |c: &str| format!("<a:solidFill><a:srgbClr val=\"{c}\"/></a:solidFill>");
        let none = "<a:ln><a:noFill/></a:ln>";
        let mut labels = format!(
            "<c:cat><c:strRef><c:f>Sheet1!$A$2:$A${last}</c:f><c:strCache><c:ptCount val=\"{}\"/>",
            self.labels.len()
        );
        for (i, l) in self.labels.iter().enumerate() {
            let _ = write!(labels, "<c:pt idx=\"{i}\"><c:v>{}</c:v></c:pt>", esc(l));
        }
        labels.push_str("</c:strCache></c:strRef></c:cat>");
        let few = self.labels.len() * self.series.len() <= 12;
        let pie = self.kind == ChartKind::Pie;
        let mut series = String::new();
        for (i, s) in self.series.iter().enumerate() {
            let column = char::from(b'B' + i as u8);
            let colour = style.accents[i % style.accents.len()];
            let _ = write!(
                series,
                "<c:ser><c:idx val=\"{i}\"/><c:order val=\"{i}\"/><c:tx><c:strRef><c:f>Sheet1!${column}$1</c:f>\
                 <c:strCache><c:ptCount val=\"1\"/><c:pt idx=\"0\"><c:v>{}</c:v></c:pt></c:strCache></c:strRef></c:tx>",
                esc(&s.name)
            );
            match self.kind {
                ChartKind::Columns | ChartKind::Bars => {
                    let _ = write!(
                        series,
                        "<c:spPr>{}{none}</c:spPr><c:invertIfNegative val=\"0\"/>",
                        fill(colour)
                    );
                }
                ChartKind::Line => {
                    let _ = write!(
                        series,
                        "<c:spPr><a:ln w=\"34925\" cap=\"rnd\">{0}<a:round/></a:ln></c:spPr><c:marker>\
                         <c:symbol val=\"circle\"/><c:size val=\"6\"/><c:spPr>{0}{none}</c:spPr></c:marker>",
                        fill(colour)
                    );
                }
                ChartKind::Pie => {
                    for p in 0..self.labels.len() {
                        let _ = write!(
                            series,
                            "<c:dPt><c:idx val=\"{p}\"/><c:bubble3D val=\"0\"/><c:spPr>{}<a:ln w=\"19050\">{}</a:ln></c:spPr></c:dPt>",
                            fill(style.accents[p % style.accents.len()]),
                            fill(style.paper)
                        );
                    }
                }
            }
            if few || pie {
                let place = match self.kind {
                    ChartKind::Columns | ChartKind::Bars | ChartKind::Pie => "outEnd",
                    ChartKind::Line => "t",
                };
                let _ = write!(
                    series,
                    "<c:dLbls><c:numFmt formatCode=\"{format}\" sourceLinked=\"0\"/><c:spPr><a:noFill/>{none}</c:spPr>\
                     <c:dLblPos val=\"{place}\"/><c:showLegendKey val=\"0\"/><c:showVal val=\"1\"/>\
                     <c:showCatName val=\"0\"/><c:showSerName val=\"0\"/><c:showPercent val=\"0\"/>\
                     <c:showBubbleSize val=\"0\"/></c:dLbls>"
                );
            }
            series.push_str(&labels);
            let _ = write!(
                series,
                "<c:val><c:numRef><c:f>Sheet1!${column}$2:${column}${last}</c:f><c:numCache>\
                 <c:formatCode>General</c:formatCode><c:ptCount val=\"{}\"/>",
                s.values.len()
            );
            for (p, v) in s.values.iter().enumerate() {
                if let Some(v) = v {
                    let _ = write!(series, "<c:pt idx=\"{p}\"><c:v>{v}</c:v></c:pt>");
                }
            }
            series.push_str("</c:numCache></c:numRef></c:val>");
            if self.kind == ChartKind::Line {
                series.push_str("<c:smooth val=\"0\"/>");
            }
            series.push_str("</c:ser>");
        }
        let across = self.kind == ChartKind::Bars;
        let axes = "<c:axId val=\"111\"/><c:axId val=\"222\"/>";
        let mut plot = match self.kind {
            ChartKind::Columns | ChartKind::Bars => format!(
                "<c:barChart><c:barDir val=\"{}\"/><c:grouping val=\"clustered\"/><c:varyColors val=\"0\"/>{series}\
                 <c:gapWidth val=\"60\"/><c:overlap val=\"-8\"/>{axes}</c:barChart>",
                if across { "bar" } else { "col" }
            ),
            ChartKind::Line => format!(
                "<c:lineChart><c:grouping val=\"standard\"/><c:varyColors val=\"0\"/>{series}<c:marker val=\"1\"/>{axes}</c:lineChart>"
            ),
            ChartKind::Pie => format!(
                "<c:pieChart><c:varyColors val=\"1\"/>{series}<c:firstSliceAng val=\"0\"/></c:pieChart>"
            ),
        };
        if !pie {
            let (names, numbers) = if across { ("l", "b") } else { ("b", "l") };
            // Horizontal bars are read from the top, as the labels were given.
            let order = if across { "maxMin" } else { "minMax" };
            let line = format!("<a:ln w=\"9525\">{}</a:ln>", fill(style.line));
            let _ = write!(
                plot,
                "<c:catAx><c:axId val=\"111\"/><c:scaling><c:orientation val=\"{order}\"/></c:scaling><c:delete val=\"0\"/>\
                 <c:axPos val=\"{names}\"/><c:numFmt formatCode=\"General\" sourceLinked=\"0\"/><c:majorTickMark val=\"none\"/>\
                 <c:minorTickMark val=\"none\"/><c:tickLblPos val=\"low\"/><c:spPr>{line}</c:spPr><c:crossAx val=\"222\"/>\
                 <c:crosses val=\"autoZero\"/><c:auto val=\"0\"/><c:lblAlgn val=\"ctr\"/><c:lblOffset val=\"100\"/>\
                 <c:noMultiLvlLbl val=\"0\"/></c:catAx><c:valAx><c:axId val=\"222\"/><c:scaling><c:orientation val=\"minMax\"/>\
                 </c:scaling><c:delete val=\"0\"/><c:axPos val=\"{numbers}\"/><c:majorGridlines><c:spPr>{line}</c:spPr>\
                 </c:majorGridlines><c:numFmt formatCode=\"{format}\" sourceLinked=\"0\"/><c:majorTickMark val=\"none\"/>\
                 <c:minorTickMark val=\"none\"/><c:tickLblPos val=\"nextTo\"/><c:spPr>{none}</c:spPr><c:crossAx val=\"111\"/>\
                 <c:crosses val=\"{}\"/><c:crossBetween val=\"between\"/></c:valAx>",
                if across { "max" } else { "autoZero" }
            );
        }
        let legend = if pie || self.series.len() > 1 {
            format!(
                "<c:legend><c:legendPos val=\"{}\"/><c:overlay val=\"0\"/></c:legend>",
                if pie { "r" } else { "t" }
            )
        } else {
            String::new()
        };
        format!(
            "<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" \
             xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
             xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><c:roundedCorners val=\"0\"/>\
             <c:chart><c:autoTitleDeleted val=\"1\"/><c:plotArea><c:layout/>{plot}<c:spPr><a:noFill/></c:spPr></c:plotArea>\
             {legend}<c:plotVisOnly val=\"1\"/><c:dispBlanksAs val=\"gap\"/></c:chart><c:spPr><a:noFill/>{none}</c:spPr>\
             <c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz=\"1400\">{}<a:latin typeface=\"{}\"/></a:defRPr></a:pPr>\
             <a:endParaRPr lang=\"{}\"/></a:p></c:txPr><c:externalData r:id=\"rId1\"><c:autoUpdate val=\"0\"/></c:externalData>\
             </c:chartSpace>",
            fill(style.muted),
            style.body,
            esc(if language.is_empty() { "en" } else { language })
        )
    }
}
