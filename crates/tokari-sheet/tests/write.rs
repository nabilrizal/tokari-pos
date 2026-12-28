use tokari_sheet::csv_bytes;

fn row(cells: &[&str]) -> Vec<String> {
    cells.iter().map(|c| c.to_string()).collect()
}

fn read_back(bytes: &[u8]) -> Vec<Vec<String>> {
    let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap();
    csv::ReaderBuilder::new()
        .delimiter(b';')
        .has_headers(false)
        .from_reader(text)
        .records()
        .map(|r| r.unwrap().iter().map(String::from).collect())
        .collect()
}

#[test]
fn starts_with_a_bom_and_uses_semicolons() {
    let bytes = csv_bytes(&[row(&["nama", "harga"]), row(&["Kopi é", "3500"])]);
    assert_eq!(
        String::from_utf8(bytes).unwrap(),
        "\u{feff}nama;harga\r\nKopi é;3500\r\n"
    );
}

#[test]
fn quotes_keep_columns_in_place() {
    let rows = [row(&["a;b", "say \"hi\"", "two\nlines", "", "end"])];
    assert_eq!(read_back(&csv_bytes(&rows)), rows);
}

#[test]
fn formula_like_cells_are_defused() {
    let rows = [row(&["=1+1", "+62", "-5+1", "@x", "\t=1", "Teh - manis"])];
    assert_eq!(
        read_back(&csv_bytes(&rows)),
        [row(&[
            "'=1+1",
            "'+62",
            "'-5+1",
            "'@x",
            "'\t=1",
            "Teh - manis"
        ])]
    );
}
