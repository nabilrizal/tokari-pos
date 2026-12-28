/// A CSV file that Excel opens in columns under Indonesian settings: semicolons
/// and a byte order mark.
pub fn csv_bytes(rows: &[Vec<String>]) -> Vec<u8> {
    let mut out = String::from("\u{feff}");
    for row in rows {
        for (i, cell) in row.iter().enumerate() {
            if i > 0 {
                out.push(';');
            }
            push_cell(&mut out, cell);
        }
        out.push_str("\r\n");
    }
    out.into_bytes()
}

fn push_cell(out: &mut String, cell: &str) {
    // A name such as `=cmd()` must be shown by the spreadsheet, not run.
    let defused = cell.trim_start().starts_with(['=', '+', '-', '@']);
    let prefix = if defused { "'" } else { "" };
    if cell.contains([';', ',', '"', '\n', '\r']) {
        out.push('"');
        out.push_str(prefix);
        out.push_str(&cell.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(prefix);
        out.push_str(cell);
    }
}
