# ADR-0162: Word, Excel and PowerPoint files

- Status: accepted
- Date: 2026-12-25
- Extends: ADR-0110 (text files written by the assistant), ADR-0073 (documents that are read), ADR-0157 (what is on or off)

## Context

People ask for a presentation, a budget or a letter, and expect a file they open and go on with. The assistant could write text
files only. A program in the workshop can make an Office file with Python, but the workshop is off on most instances, and what comes
out depends on the program the model writes that day. Files had no preview of these formats either.

## Decision

- **A tool writes them, `write_office_file`, and this program puts them together** (`crates/office`). The model says what is in the
  file (a text in Markdown, slides, or sheets) and never how it is drawn. It works on every instance, on a small server, without the
  sandbox, and nothing is sent anywhere.
- **The files are real ones.** Headings are Word's styles and a table of contents leads to them; slides are made from three layouts
  with a theme, so that a new slide looks like the others; charts of slides and sheets are charts, with their numbers, not pictures;
  totals are formulas. In a Word file, the charts are the pictures an email gets (`bragnan_views`).
- **Excel files are written by `rust_xlsxwriter`** (MIT or Apache-2.0, no other dependency than `zip`). Word and PowerPoint files are written
  here: the crates found for them write no charts or no themes, or are young, and what is needed is a few kinds of parts of a
  published standard (ISO/IEC 29500).
- **The place of what is on a slide is decided here**: the largest size of text that fits. What fits at no readable size is sent back to
  the model with the number of the slide, to be cut in two. A slide is never overflowing nor written in eight points.
- **Five looks** (colours and fonts), the same in the three kinds. The fonts are those of Office, which LibreOffice replaces by others of
  the same widths.
- **Nothing in a file reaches outside of it.** No macro; pictures come from Files and are inside the file, encoded again; links lead to
  pages and addresses only. A formula uses one of a list of functions that compute: `WEBSERVICE`, `HYPERLINK`, `IMAGE`, `INDIRECT`, a link to another
  workbook or to a program are refused. What the assistant read could have asked for one of them, to send the content of the cells away
  when the person opens the file.
- **Usual formulas are worked out when the file is written**, and their results kept beside them as Excel does: a preview and a phone show
  them, and a formula that gives an error is sent back to the model. The others are worked out by the program that opens the file.
- **It writes again only a file it wrote**, as a new version. A document of the person is never written over: what this tool does not know
  how to say would be lost. To change one and keep its layout, the workshop
  has a whole Linux, with the programs the person installs there.
- **The three formats are shown** in Files and under the answer. They are read in the browser of the person, with libraries loaded
  when a file is opened (`docx-preview`, `@jvmr/pptx-to-html`), or, for sheets, by a reader of our own. What comes out is put in a frame without scripts and
  without an origin: a document received by email cannot run anything nor read the page around it.
- **On at first**: it writes in the Files of the person who asks, as `write_file` does. An administrator turns it off in Administration, Features.

## Consequences

- A preview is close to the file, not exact, and says so.
- What the model cannot say (a footnote, a form, an animation) is not in the file. It can be added where it is needed most, in the
  content the tool takes.
- The list of functions of formulas is ours to keep: a missing one is refused with its name.
