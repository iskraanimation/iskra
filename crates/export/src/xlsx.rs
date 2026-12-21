//! Writes one sheet of a table as an Excel workbook: a heading, rows of whole numbers under it,
//! each row named by its first cell, and a last row that adds them up. An .xlsx file is a ZIP
//! archive of a few XML files; they are stored in it as they are, not packed, as they are small.

/// A sheet to write: `head` names the columns, the first being that of the rows' names.
pub struct Sheet<'a> {
    pub name: &'a str,
    pub head: Vec<String>,
    pub rows: Vec<(String, Vec<u32>)>,
}

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const RELATIONS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const TYPES: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";

/// `text` as it is written between tags or in an attribute: what XML can't hold is left out.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c if (c < ' ' && c != '\t') || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => out.push(c),
        }
    }
    out
}

/// A column's letters: A for 0, AA for 26.
fn column(mut at: usize) -> String {
    let mut letters = Vec::new();
    loop {
        letters.push(char::from(b'A' + (at % 26) as u8));
        if at < 26 {
            return letters.iter().rev().collect();
        }
        at = at / 26 - 1;
    }
}

/// A sheet's name as Excel takes one: at most 31 characters, and none of those it forbids.
fn sheet_name(name: &str) -> String {
    let kept: String = name.chars().map(|c| if matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\') { ' ' } else { c }).take(31).collect();
    let kept = kept.trim().trim_matches('\'');
    if kept.is_empty() { "Sheet".to_string() } else { kept.to_string() }
}

/// The styles the cells name: 0 plain, 1 bold for the heading, 2 bold over a line for the sums.
fn styles() -> String {
    let font = |bold: &str| format!("<font>{bold}<sz val=\"11\"/><name val=\"Calibri\"/></font>");
    let border = |top: &str| format!("<border><left/><right/>{top}<bottom/><diagonal/></border>");
    format!(
        "<styleSheet xmlns=\"{MAIN}\"><fonts count=\"2\">{}{}</fonts>\
         <fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills>\
         <borders count=\"2\">{}{}</borders>\
         <cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>\
         <cellXfs count=\"3\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/>\
         <xf numFmtId=\"0\" fontId=\"1\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyFont=\"1\"/>\
         <xf numFmtId=\"0\" fontId=\"1\" fillId=\"0\" borderId=\"1\" xfId=\"0\" applyFont=\"1\" applyBorder=\"1\"/></cellXfs></styleSheet>",
        font(""),
        font("<b/>"),
        border("<top/>"),
        border("<top style=\"thin\"><color auto=\"1\"/></top>"),
    )
}

fn cells(sheet: &Sheet) -> String {
    let text = |at: usize, row: usize, style: u8, text: &str| {
        format!("<c r=\"{}{row}\" s=\"{style}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>", column(at), escaped(text))
    };
    let mut out = String::new();
    let widest = |at: usize| {
        let names = sheet.rows.iter().map(|(name, _)| name.as_str()).filter(|_| at == 0);
        names.chain([sheet.head[at].as_str()]).map(|text| text.chars().count()).max().unwrap_or(0)
    };
    for at in 0..sheet.head.len() {
        let width = (widest(at) + 3).clamp(8, 60);
        out += &format!("<col min=\"{0}\" max=\"{0}\" width=\"{width}\" customWidth=\"1\"/>", at + 1);
    }
    out = format!(
        "<worksheet xmlns=\"{MAIN}\"><sheetViews><sheetView workbookViewId=\"0\">\
         <pane xSplit=\"1\" ySplit=\"1\" topLeftCell=\"B2\" activePane=\"bottomRight\" state=\"frozen\"/></sheetView></sheetViews>\
         <cols>{out}</cols><sheetData><row r=\"1\">"
    );
    out.extend(sheet.head.iter().enumerate().map(|(at, name)| text(at, 1, 1, name)));
    out += "</row>";
    for (at, (name, numbers)) in sheet.rows.iter().enumerate() {
        let row = at + 2;
        out += &format!("<row r=\"{row}\">{}", text(0, row, 0, name));
        out.extend(numbers.iter().enumerate().map(|(at, number)| format!("<c r=\"{}{row}\"><v>{number}</v></c>", column(at + 1))));
        out += "</row>";
    }
    // The sums are formulas, with what they come to for what doesn't work them out itself.
    let (last, row) = (sheet.rows.len() + 1, sheet.rows.len() + 2);
    out += &format!("<row r=\"{row}\">{}", text(0, row, 2, "Total"));
    for at in 1..sheet.head.len() {
        let sum: u64 = sheet.rows.iter().filter_map(|(_, numbers)| numbers.get(at - 1)).map(|number| u64::from(*number)).sum();
        let letters = column(at);
        out += &format!("<c r=\"{letters}{row}\" s=\"2\"><f>SUM({letters}2:{letters}{last})</f><v>{sum}</v></c>");
    }
    out + "</row></sheetData></worksheet>"
}

/// The workbook's bytes, of `sheet` alone.
pub fn workbook(sheet: &Sheet) -> Vec<u8> {
    let part = |path: &str, kind: &str| format!("<Override PartName=\"/xl/{path}.xml\" ContentType=\"{TYPES}.{kind}+xml\"/>");
    let types = format!(
        "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
         <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/>{}{}{}</Types>",
        part("workbook", "sheet.main"),
        part("worksheets/sheet1", "worksheet"),
        part("styles", "styles"),
    );
    let relation = |id: u32, kind: &str, to: &str| format!("<Relationship Id=\"rId{id}\" Type=\"{OFFICE}/{kind}\" Target=\"{to}\"/>");
    let relations = |inside: String| format!("<Relationships xmlns=\"{RELATIONS}\">{inside}</Relationships>");
    let book = format!(
        "<workbook xmlns=\"{MAIN}\" xmlns:r=\"{OFFICE}\"><sheets><sheet name=\"{}\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>",
        escaped(&sheet_name(sheet.name))
    );
    let files = [
        ("[Content_Types].xml", types),
        ("_rels/.rels", relations(relation(1, "officeDocument", "xl/workbook.xml"))),
        ("xl/workbook.xml", book),
        ("xl/_rels/workbook.xml.rels", relations(relation(1, "worksheet", "worksheets/sheet1.xml") + &relation(2, "styles", "styles.xml"))),
        ("xl/styles.xml", styles()),
        ("xl/worksheets/sheet1.xml", cells(sheet)),
    ];
    zip(files.map(|(name, xml)| (name, format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n{xml}").into_bytes())).as_slice())
}

/// The checksum a ZIP archive has of each file.
fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |crc, byte| (0..8).fold(crc ^ u32::from(*byte), |crc, _| if crc & 1 == 1 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 }))
}

/// A ZIP archive of `files`, each stored as it is.
fn zip(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let (mut out, mut directory) = (Vec::new(), Vec::new());
    let put16 = |to: &mut Vec<u8>, values: &[u16]| values.iter().for_each(|value| to.extend(value.to_le_bytes()));
    let put32 = |to: &mut Vec<u8>, values: &[u32]| values.iter().for_each(|value| to.extend(value.to_le_bytes()));
    for (name, bytes) in files {
        let (at, size) = (out.len() as u32, bytes.len() as u32);
        // What both headers have alike: the version that reads it, no flags, stored, a date
        // that is always the first a ZIP can say (1 January 1980), the checksum and the sizes.
        let mut alike = Vec::new();
        put16(&mut alike, &[20, 0, 0, 0, 0x21]);
        put32(&mut alike, &[crc32(bytes), size, size]);
        put16(&mut alike, &[name.len() as u16, 0]);
        put32(&mut out, &[0x0403_4b50]);
        out.extend(&alike);
        out.extend(name.as_bytes());
        out.extend(bytes);
        put32(&mut directory, &[0x0201_4b50]);
        put16(&mut directory, &[20]);
        directory.extend(&alike);
        put16(&mut directory, &[0, 0, 0]);
        put32(&mut directory, &[0, at]);
        directory.extend(name.as_bytes());
    }
    let (at, count) = (out.len() as u32, files.len() as u16);
    out.extend(&directory);
    put32(&mut out, &[0x0605_4b50]);
    put16(&mut out, &[0, 0, count, count]);
    put32(&mut out, &[directory.len() as u32, at]);
    put16(&mut out, &[0]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_are_lettered_as_excel_letters_them() {
        assert_eq!([0, 25, 26, 51, 52, 701, 702].map(column), ["A", "Z", "AA", "AZ", "BA", "ZZ", "AAA"]);
    }

    #[test]
    fn the_checksum_is_the_one_of_zip() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn names_are_written_so_that_the_file_still_reads() {
        assert_eq!(escaped("Q&A <\"1\">\u{1}"), "Q&amp;A &lt;&quot;1&quot;&gt;");
        assert_eq!([sheet_name("Ep. 1/2: [final]"), sheet_name("  "), sheet_name(&"x".repeat(40))], ["Ep. 1 2   final", "Sheet", &"x".repeat(31)]);
    }
}
