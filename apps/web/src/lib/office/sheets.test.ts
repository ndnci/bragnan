// @vitest-environment jsdom
import JSZip from "jszip";
import { describe, expect, it } from "vitest";
import { columnName, columnOf, readSheets, shown } from "./sheets";

/** What `Intl` puts between a number and its sign changes with its data: one kind of space here. */
const plain = (text: string) => text.replace(/[\u00a0\u202f]/g, " ");

describe("a number as its cell shows it", () => {
  it("follows its format and the person's language", () => {
    expect(shown(1234.5, "#,##0.00", "en")).toBe("1,234.50");
    expect(plain(shown(1234.5, '#,##0.00"\u00a0€"', "fr"))).toBe("1 234,50 €");
    expect(shown(1234.5, '"$"#,##0', "en")).toBe("$1,235");
    expect(shown(0.256, "0.0%", "en")).toBe("25.6%");
    expect(shown(0.1 + 0.2, "General", "en")).toBe("0.3");
    expect(shown(-3, "0;[Red]-0", "en")).toBe("-3");
  });
  it("knows days and hours", () => {
    expect(shown(46381, "yyyy-mm-dd", "en")).toBe("Dec 25, 2026");
    expect(plain(shown(46381.75, "yyyy-mm-dd hh:mm", "en"))).toBe("Dec 25, 2026, 6:00 PM");
    expect(shown(44919, "yyyy-mm-dd", "en", true)).toBe("Dec 25, 2026");
  });
});

describe("the names of columns", () => {
  it("go both ways", () => {
    for (const [index, name] of [
      [0, "A"],
      [25, "Z"],
      [26, "AA"],
      [701, "ZZ"],
      [702, "AAA"],
    ] as const) {
      expect(columnName(index)).toBe(name);
      expect(columnOf(`${name}12`)).toBe(index);
    }
  });
});

describe("an Excel file", () => {
  const main = 'xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"';
  const file = (sheet: string) => {
    const zip = new JSZip();
    zip.file(
      "xl/workbook.xml",
      `<workbook ${main} xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Costs" r:id="rId1"/><sheet name="Secret" state="hidden" r:id="rId1"/></sheets></workbook>`,
    );
    zip.file(
      "xl/_rels/workbook.xml.rels",
      '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>',
    );
    zip.file(
      "xl/sharedStrings.xml",
      `<sst ${main}><si><t>What</t></si><si><r><t>&lt;b&gt;P</t></r><r><t>en</t></r></si></sst>`,
    );
    zip.file(
      "xl/styles.xml",
      `<styleSheet ${main}><fonts><font/><font><b/></font></fonts><cellStyleXfs><xf numFmtId="9"/></cellStyleXfs><cellXfs><xf numFmtId="0" fontId="0"/><xf numFmtId="4" fontId="1"/></cellXfs></styleSheet>`,
    );
    zip.file("xl/worksheets/sheet1.xml", `<worksheet ${main}><sheetData>${sheet}</sheetData></worksheet>`);
    return zip;
  };

  it("is read as text, its empty places kept", async () => {
    const rows =
      '<row r="1"><c r="A1" t="s"><v>0</v></c></row><row r="3"><c r="A3" t="s"><v>1</v></c><c r="C3" s="1"><f>1+1</f><v>1234.5</v></c><c r="D3"/></row>';
    const [sheet, none] = await readSheets(file(rows), "en");
    expect(none).toBeUndefined();
    expect(sheet).toMatchObject({ name: "Costs", total: 3, fromRight: false });
    expect(sheet!.rows.map((r) => r.map((c) => c.text))).toEqual([["What"], [], ["<b>Pen", "", "1,234.50"]]);
    expect(sheet!.rows[2]![2]).toEqual({ text: "1,234.50", number: true, bold: true });
  });

  it("is refused when it is something else", async () => {
    await expect(readSheets(new JSZip(), "en")).rejects.toThrow();
    await expect(readSheets(file("<row>"), "en")).rejects.toThrow();
  });
});
